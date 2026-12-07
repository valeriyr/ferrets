//! Registry of all content-defined entity types and resource kinds.

use std::collections::{BTreeMap, BTreeSet};

use bevy_ecs::prelude::*;
use ferrets_geometry::{cell_pos::CellPos, cell_rect::CellRect, cell_size::CellSize};
use ferrets_math::{FixedI64, FixedU64};
use ferrets_nav_grid::{
    cliff_crossing::CliffCrossing, layer_id::LayerId, layer_mask::LayerMask, terrain_id::TerrainId,
    terrain_mask::TerrainMask,
};

use crate::{
    annex::{AloneConduct, AnnexLife},
    area::Area,
    attack::{AttackDef, Delivery, Weapon},
    brood::BroodlingDef,
    build::BuilderAttendance,
    cost::Cost,
    detection::Detection,
    domain::{DomainDef, DomainId},
    entity_buffs::{EntityBuffDef, EntityBuffId, Lasting},
    entity_effect::EntityEffect,
    entity_modifiers::EntityModifiers,
    entity_stats::{ENTITY_BUILTIN_STATS, EntityStatDef, EntityStatId},
    entity_type_def::{EntityTypeDef, EntityTypeId},
    field::{Emission, FieldDef, FieldGrowth, FieldId, FieldPlacement},
    gateway::{Doors, GatewayDef, Joins},
    holder::Holder,
    kinds::{Kind, Kinds},
    layer::{LayerDef, LayerLevel},
    location::{LocationDef, Occupancy, Outline, Solidity},
    morph::{MorphCourse, MorphPlacement, ViaInterrupted},
    movement::Precedence,
    network::{NetworkDef, NetworkId},
    player_buffs::{PlayerBuffDef, PlayerBuffId},
    player_stats::{PLAYER_BUILTIN_STATS, PlayerStatId},
    pool::PoolInitial,
    pool_def::{POOL_BUILTINS, PoolDef, PoolId, PoolRole},
    pool_shift::PoolShift,
    projectile::{Aim, ProjectileDef, ProjectileId},
    quantity::Quantity,
    relation::{Relation, Relations},
    repair::RepairCost,
    requirement::{Bound, Requirement, Scope, Threshold},
    research::{ResearchDef, ResearchId},
    rise::RisePool,
    skills::{
        Casting, Count, EntityCastEffect, EntityCastTarget, FromAimTo, FromCasterTo, Journey,
        PlayerCastEffect, Reach, SkillCaster, SkillDef, SkillId, SummonArrival, SummonAt,
        SummonPlacement, Whom,
    },
    stand::StandingAct,
    stats::EntityModifier,
    tags,
    terrains::Terrains,
    tunnel::{Passage, TunnelDef, TunnelId},
    turret::{TurretDef, TurretId, WeaponConduct},
    work::{Crewing, WorkPresence},
};

/// Stores every [`EntityTypeDef`], indexed by [`EntityTypeId`] and looked up by
/// type name, as well as all the other registered content.
///
/// Everything is held in ordered containers, so iteration over the registry is
/// deterministic.
#[derive(Resource)]
pub struct ContentRegistry {
    /// All type definitions, indexed by [`EntityTypeId`] (registration order).
    defs: Vec<EntityTypeDef>,
    /// Type name → handle, for name lookups and name-sorted iteration.
    defs_by_name: BTreeMap<String, EntityTypeId>,
    resources: BTreeSet<String>,
    races: BTreeSet<String>,
    tags: BTreeSet<String>,
    /// Layer name → handle.
    layers: BTreeMap<String, LayerId>,
    /// All layer definitions, indexed by the layer's bit (registration order).
    layer_defs: Vec<LayerDef>,
    terrains: BTreeMap<String, TerrainId>,
    /// Domain name → handle.
    domains: BTreeMap<String, DomainId>,
    /// All domain definitions, indexed by [`DomainId`] (registration order).
    domain_defs: Vec<DomainDef>,
    fields: BTreeMap<String, FieldId>,
    field_defs: Vec<FieldDef>,
    networks: BTreeMap<String, NetworkId>,
    network_defs: Vec<NetworkDef>,
    tunnels: BTreeMap<String, TunnelId>,
    tunnel_defs: Vec<TunnelDef>,
    entity_stats: BTreeMap<String, EntityStatId>,
    /// What each entity stat is, by registration index — the builtins first,
    /// then what content declares.
    entity_stat_defs: Vec<EntityStatDef>,
    /// Each registered pool's handle, by name — the builtins first.
    pools: BTreeMap<String, PoolId>,
    /// The stats each pool is made of, by registration index — the builtins
    /// first.
    pool_defs: Vec<PoolDef>,
    player_stats: BTreeMap<String, PlayerStatId>,
    entity_buffs: BTreeMap<String, EntityBuffId>,
    entity_buff_defs: Vec<EntityBuffDef>,
    player_buffs: BTreeMap<String, PlayerBuffId>,
    player_buff_defs: Vec<PlayerBuffDef>,
    skills: BTreeMap<String, SkillId>,
    skill_defs: Vec<SkillDef>,
    researches: BTreeMap<String, ResearchId>,
    research_defs: Vec<ResearchDef>,
    projectiles: BTreeMap<String, ProjectileId>,
    projectile_defs: Vec<ProjectileDef>,
    turrets: BTreeMap<String, TurretId>,
    turret_defs: Vec<TurretDef>,
}

impl Default for ContentRegistry {
    /// A fresh registry already carries the engine's reserved tags.
    fn default() -> Self {
        Self {
            defs: Vec::new(),
            defs_by_name: BTreeMap::new(),
            resources: BTreeSet::new(),
            races: BTreeSet::new(),
            tags: BTreeSet::from([tags::BUILDING.to_string(), tags::REMAINS.to_string()]),
            layers: BTreeMap::new(),
            layer_defs: Vec::new(),
            terrains: BTreeMap::new(),
            domains: BTreeMap::new(),
            domain_defs: Vec::new(),
            fields: BTreeMap::new(),
            field_defs: Vec::new(),
            networks: BTreeMap::new(),
            network_defs: Vec::new(),
            tunnels: BTreeMap::new(),
            tunnel_defs: Vec::new(),
            entity_stats: ENTITY_BUILTIN_STATS
                .iter()
                .map(|builtin| (builtin.name.to_string(), builtin.id))
                .collect(),
            entity_stat_defs: ENTITY_BUILTIN_STATS
                .iter()
                .map(|builtin| EntityStatDef::new(builtin.floor))
                .collect(),
            pools: POOL_BUILTINS
                .iter()
                .map(|builtin| (builtin.name.to_string(), builtin.id))
                .collect(),
            pool_defs: POOL_BUILTINS.iter().map(|builtin| builtin.def).collect(),
            player_stats: PLAYER_BUILTIN_STATS
                .iter()
                .map(|builtin| (builtin.name.to_string(), builtin.id))
                .collect(),
            entity_buffs: BTreeMap::new(),
            entity_buff_defs: Vec::new(),
            player_buffs: BTreeMap::new(),
            player_buff_defs: Vec::new(),
            skills: BTreeMap::new(),
            skill_defs: Vec::new(),
            researches: BTreeMap::new(),
            research_defs: Vec::new(),
            projectiles: BTreeMap::new(),
            projectile_defs: Vec::new(),
            turrets: BTreeMap::new(),
            turret_defs: Vec::new(),
        }
    }
}

impl ContentRegistry {
    /// Registers an entity type definition.
    ///
    /// Validates everything intrinsic to the definition or that must form an
    /// acyclic hierarchy — so resource kinds it references must be registered
    /// first. What a death leaves is *not* checked here, because a type may be
    /// registered before what it hands on; [`validate`] checks that, and that
    /// the decay chains it starts bottom out.
    /// Production catalogues (trained/built types) are *not* checked here because
    /// they may legitimately reference each other cyclically (a town hall trains a
    /// worker that builds the town hall); they are validated by [`validate`] once
    /// all content is registered. Registration is final — a type cannot be
    /// replaced — so a validated definition stays consistent.
    ///
    /// [`validate`]: Self::validate
    ///
    /// Panics if a type with the same name is already registered, or if the
    /// definition has no location, belongs to an unregistered race, references an
    /// unregistered resource kind or tag, carries a skill with an energy cost but no
    /// energy pool, delivers a hit without a damage stat, splashes onto unregistered
    /// layers, is remains without a lifetime, with live-gameplay data on it or
    /// with a dying time of its own, or projects, reads, or answers to a field
    /// this registry never minted.
    pub fn register(&mut self, def: EntityTypeDef) {
        assert!(
            !self.defs_by_name.contains_key(&def.name),
            "entity type '{}' is already registered",
            def.name
        );

        self.check_pools(&def);
        self.check_rise(&def);
        self.validate_location(&def);
        self.validate_race(&def);
        self.validate_resource_kinds(&def);
        self.validate_tags(&def);
        self.validate_layers(&def);
        self.validate_remains(&def);
        self.validate_stats(&def);
        self.validate_skills(&def);
        self.validate_researcher(&def);
        self.validate_delivery(&def);
        self.validate_repair(&def);
        self.validate_build(&def);
        self.validate_harvest(&def);
        self.validate_transport(&def);
        self.validate_gateway(&def);
        self.validate_transport_stats(&def);
        self.validate_fields(&def);

        let id = EntityTypeId::from_index(self.defs.len());
        self.defs_by_name.insert(def.name.clone(), id);
        self.defs.push(def);
    }

    /// Validates every name a registered type, research or skill points at,
    /// and every declaration a type makes about itself. Call once after
    /// everything has been registered.
    ///
    /// These references cannot be checked at registration time: production
    /// catalogues may form cycles, and a filter may name a type registered
    /// after it — or the very type that carries it. This pass checks them
    /// against the complete registry, in any registration order.
    ///
    /// Panics, naming the offending type and reference, when any name a
    /// registered type points at does not resolve against the complete
    /// registry, or when a declaration cannot be carried out by the type that
    /// makes it. Each `validate_*` below states the terms it enforces.
    pub fn validate(&self) {
        self.validate_pools();
        for def in &self.defs {
            self.validate_trains(def);
            self.validate_warps(def);
            self.validate_builds(def);
            self.validate_carries(def);
            self.validate_repairs(def);
            self.validate_requires(&format!("entity type '{}'", def.name), &def.requires);
            self.validate_passives(def);
            self.validate_standing_asked(def);
            self.validate_change_requires(def);
            self.validate_pool_stats(def);
            self.validate_bonus_damage_vs(def);
            self.validate_morphs(def);
            self.validate_crews(def);
            self.validate_self_work(def);
            self.validate_berths(def);
            self.validate_harvest_sources(def);
            self.validate_overbuilds(def);
            self.validate_docks(def);
            self.validate_annex(def);
            self.validate_breeder(def);
            self.validate_broodling(def);
            self.validate_leaves(def);
            self.validate_holder_loops(def);
        }
        for (name, &id) in &self.researches {
            self.validate_requires(
                &format!("research '{name}'"),
                &self.research_defs[id.index()].requires,
            );
        }
        for (name, &id) in &self.skills {
            self.validate_requires(
                &format!("skill '{name}'"),
                &self.skill_defs[id.index()].requires,
            );
            self.validate_cast_requires(name, &self.skill_defs[id.index()]);
            self.validate_aim(name, &self.skill_defs[id.index()]);
            self.validate_journey(name, &self.skill_defs[id.index()]);
        }
        for (name, &id) in &self.entity_buffs {
            self.validate_while(name, &self.entity_buff_defs[id.index()]);
        }
        self.validate_joins();
        self.validate_requirements_attainable();
    }

    /// Returns the definition for the given type name, or `None` if not registered.
    pub fn entity(&self, name: &str) -> Option<&EntityTypeDef> {
        self.defs_by_name
            .get(name)
            .map(|&id| &self.defs[id.index()])
    }

    /// Returns the definition for the given handle.
    pub fn def(&self, id: EntityTypeId) -> &EntityTypeDef {
        &self.defs[id.index()]
    }

    /// Returns the handle for the given type name, or `None` if not registered.
    pub fn type_id(&self, name: &str) -> Option<EntityTypeId> {
        self.defs_by_name.get(name).copied()
    }

    /// Returns every registered entity type definition, in ascending name order.
    pub fn entities(&self) -> impl Iterator<Item = &EntityTypeDef> {
        self.defs_by_name.values().map(|&id| &self.defs[id.index()])
    }

    /// Returns the registered resource kinds, in ascending order.
    pub fn resources(&self) -> impl Iterator<Item = &str> {
        self.resources.iter().map(String::as_str)
    }

    /// Registers a resource kind (gold, wood, …).
    ///
    /// Panics if `kind` is empty.
    pub fn register_resource(&mut self, kind: impl Into<String>) {
        let kind = kind.into();
        assert!(!kind.is_empty(), "kind must not be empty");
        self.resources.insert(kind);
    }

    /// Returns `true` if `kind` is a registered resource kind.
    pub fn has_resource(&self, kind: &str) -> bool {
        self.resources.contains(kind)
    }

    /// Registers a race (human, orc, …).
    ///
    /// Panics if `name` is empty.
    pub fn register_race(&mut self, name: impl Into<String>) {
        let name = name.into();
        assert!(!name.is_empty(), "race name must not be empty");
        self.races.insert(name);
    }

    /// Returns `true` if `name` is a registered race.
    pub fn has_race(&self, name: &str) -> bool {
        self.races.contains(name)
    }

    /// Registers a classification tag (building, …).
    ///
    /// Panics if `tag` is empty.
    pub fn register_tag(&mut self, tag: impl Into<String>) {
        let tag = tag.into();
        assert!(!tag.is_empty(), "tag must not be empty");
        self.tags.insert(tag);
    }

    /// Returns `true` if `tag` is a registered tag.
    pub fn has_tag(&self, tag: &str) -> bool {
        self.tags.contains(tag)
    }

    /// Registers a navigation layer (ground, air, …) at `level`, its levels
    /// blocking the sight of viewers on the layers named in `relief_blocks`,
    /// and returns its assigned [`LayerId`]. `relief_blocks` names the layer
    /// itself or layers registered before it; an empty list blocks no one.
    ///
    /// Ids are assigned in registration order, so identical content registered
    /// in the same order resolves to identical ids everywhere.
    ///
    /// Panics if `name` is empty, the layer is already registered, its range
    /// runs downward, it shares a level with a registered layer, all layer
    /// ids are already assigned, the layer is at one level and
    /// `relief_blocks` names any layer, or it names a layer not registered or
    /// not below it.
    pub fn register_layer(
        &mut self,
        name: impl Into<String>,
        level: LayerLevel,
        relief_blocks: &[&str],
    ) -> LayerId {
        let name = name.into();
        assert!(!name.is_empty(), "layer name must not be empty");
        assert!(
            !self.layers.contains_key(&name),
            "layer '{name}' is already registered"
        );
        match level {
            LayerLevel::Range { from, to } => assert!(
                from <= to,
                "layer '{name}' spans levels {from} to {to}, which run downward"
            ),
            LayerLevel::At(_) => {}
        }
        if let Some((other, _)) = self
            .layers
            .iter()
            .find(|(_, layer)| self.layer_def(**layer).level().meets(level))
        {
            panic!(
                "layer '{name}' at {level} shares a level with layer '{other}' at {}",
                self.layer_def(self.layers[other]).level()
            );
        }

        let bit = u32::try_from(self.layers.len()).unwrap();
        assert!(
            bit < u32::BITS,
            "all {} layer ids are already assigned",
            u32::BITS
        );
        let id = LayerId::new(1 << bit);
        let relief_blocks = self.resolve_relief_blocks(&name, id, level, relief_blocks);
        self.layers.insert(name, id);
        self.layer_defs.push(LayerDef::new(level, relief_blocks));
        id
    }

    /// Returns the definition of a registered layer.
    ///
    /// Panics if `layer` was not minted by this registry.
    pub fn layer_def(&self, layer: LayerId) -> &LayerDef {
        &self.layer_defs[layer.trailing_zeros() as usize]
    }

    /// Returns `true` if `name` is a registered navigation layer.
    pub fn has_layer(&self, name: &str) -> bool {
        self.layers.contains_key(name)
    }

    /// Returns the id assigned to the given layer name, or `None` if not
    /// registered.
    pub fn layer(&self, name: &str) -> Option<LayerId> {
        self.layers.get(name).copied()
    }

    /// Returns every registered navigation layer with its assigned id, in
    /// ascending name order.
    pub fn layers(&self) -> impl Iterator<Item = (&str, LayerId)> {
        self.layers.iter().map(|(name, &id)| (name.as_str(), id))
    }

    /// Registers an entity stat (health, damage, …) and returns its assigned
    /// [`EntityStatId`].
    ///
    /// Ids are assigned in registration order. The built-in stats are
    /// pre-registered first, so their ids are the [`EntityStatId`] constants, and
    /// content-declared stats follow.
    ///
    /// `floor` is the smallest effective value it may fold to: a non-zero one
    /// marks a stat whose zero the consumer can never mean — a reach of
    /// nothing, a cast worked over no time — so a debuff deep enough to reach
    /// it holds there instead.
    ///
    /// Panics if `name` is empty, is already registered — a second declaration
    /// would leave the floor depending on which of them ran first — or already
    /// names a player stat, the two vocabularies being separate.
    pub fn register_entity_stat(
        &mut self,
        name: impl Into<String>,
        floor: FixedU64,
    ) -> EntityStatId {
        let name = name.into();
        assert!(!name.is_empty(), "stat name must not be empty");
        assert!(
            !self.player_stats.contains_key(&name),
            "'{name}' is already registered as a player stat"
        );
        assert!(
            !self.entity_stats.contains_key(&name),
            "entity stat '{name}' is already registered"
        );

        let id = EntityStatId::from_index(self.entity_stats.len());
        self.entity_stats.insert(name, id);
        self.entity_stat_defs.push(EntityStatDef::new(floor));
        id
    }

    /// What every registered entity stat is, by registration index.
    pub fn entity_stat_defs(&self) -> &[EntityStatDef] {
        &self.entity_stat_defs
    }

    /// What `stat` is, as it was registered.
    pub fn entity_stat_def(&self, stat: EntityStatId) -> &EntityStatDef {
        self.entity_stat_defs
            .get(stat.index())
            .expect("a stat id comes from this registry")
    }

    /// Returns `true` if `name` is a registered entity stat.
    pub fn has_entity_stat(&self, name: &str) -> bool {
        self.entity_stats.contains_key(name)
    }

    /// Returns the [`EntityStatId`] for the given stat name, or `None` if not registered.
    pub fn entity_stat(&self, name: &str) -> Option<EntityStatId> {
        self.entity_stats.get(name).copied()
    }

    /// The stats `pool` is made of.
    pub fn pool_def(&self, pool: PoolId) -> &PoolDef {
        self.pool_defs
            .get(pool.index())
            .expect("a pool id names a registered pool")
    }

    /// Returns the [`PoolId`] for the given pool name, or `None` if not
    /// registered.
    pub fn pool(&self, name: &str) -> Option<PoolId> {
        self.pools.get(name).copied()
    }

    /// The name `pool` is registered under. Panics when `pool` is not a
    /// registered pool.
    pub fn pool_name(&self, pool: PoolId) -> &str {
        self.pools
            .iter()
            .find(|&(_, &id)| id == pool)
            .map(|(name, _)| name.as_str())
            .expect("a pool id names a registered pool")
    }

    /// The pool `stat` belongs to and the role it plays there, if it belongs
    /// to one.
    pub fn pool_role_of(&self, stat: EntityStatId) -> Option<(PoolId, PoolRole)> {
        self.pool_defs()
            .find_map(|(pool, def)| def.role_of(stat).map(|role| (pool, role)))
    }

    /// Registers a player stat (max_supply, …) and returns its assigned
    /// [`PlayerStatId`].
    ///
    /// Ids are assigned in registration order. The built-in player stats are
    /// pre-registered first, so their ids are the [`PlayerStatId`] constants, and
    /// content-declared player stats follow. Re-registering a name returns its
    /// existing id.
    ///
    /// Panics if `name` is empty or already names an entity stat.
    pub fn register_player_stat(&mut self, name: impl Into<String>) -> PlayerStatId {
        let name = name.into();
        assert!(!name.is_empty(), "player stat name must not be empty");
        assert!(
            !self.entity_stats.contains_key(&name),
            "'{name}' is already registered as an entity stat"
        );

        if let Some(&id) = self.player_stats.get(&name) {
            return id;
        }

        let id = PlayerStatId::from_index(self.player_stats.len());
        self.player_stats.insert(name, id);
        id
    }

    /// Returns `true` if `name` is a registered player stat.
    pub fn has_player_stat(&self, name: &str) -> bool {
        self.player_stats.contains_key(name)
    }

    /// Returns the [`PlayerStatId`] for the given player stat name, or `None` if
    /// not registered.
    pub fn player_stat(&self, name: &str) -> Option<PlayerStatId> {
        self.player_stats.get(name).copied()
    }

    /// Registers an entity buff definition by name and returns its assigned
    /// [`EntityBuffId`]. Ids are assigned in registration order, so identical
    /// content registered in the same order resolves to identical ids
    /// everywhere. Re-registering a name keeps the first definition and returns
    /// its existing id.
    ///
    /// Panics if `name` is empty, the buff lasts for no tick at all, its
    /// upkeep names nothing or an unregistered resource kind, a modifier list
    /// is empty or touches an unregistered entity stat, or the buff does
    /// nothing at all — no effect, no upkeep, and no interruption.
    pub fn register_entity_buff(
        &mut self,
        name: impl Into<String>,
        buff: EntityBuffDef,
    ) -> EntityBuffId {
        let name = name.into();
        assert!(!name.is_empty(), "entity buff name must not be empty");

        if let Some(&id) = self.entity_buffs.get(&name) {
            return id;
        }

        match &buff.lasting {
            Lasting::For(ticks) => {
                assert!(*ticks > 0, "entity buff '{name}' lasts for no time at all")
            }
            Lasting::Upkeep { costs, period } => {
                assert!(
                    !costs.is_empty(),
                    "entity buff '{name}' has an upkeep that costs nothing"
                );
                assert!(
                    *period > 0,
                    "entity buff '{name}' pays its upkeep every zero ticks"
                );
                for cost in costs {
                    match cost {
                        Cost::Resources(resources) => {
                            for kind in resources.keys() {
                                assert!(
                                    self.has_resource(kind),
                                    "entity buff '{name}' costs unregistered resource kind '{kind}'"
                                );
                            }
                        }
                        // Whether the pool exists is the carrying type's
                        // business, checked when a type declares a skill that
                        // applies the buff (see [`Self::validate_skills`]).
                        Cost::Energy(_) | Cost::Health(_) => {}
                    }
                }
            }
            // The requirement is checked once the registry is complete, in
            // [`Self::validate`]: it may name types registered after the buff.
            Lasting::Forever | Lasting::While(_) => {}
        }
        for effect in &buff.effects {
            match effect {
                EntityEffect::Modifiers(modifiers) => {
                    assert!(
                        !modifiers.modifiers().is_empty(),
                        "entity buff '{name}' has an effect with no modifiers"
                    );
                    for modifier in modifiers.modifiers() {
                        assert!(
                            modifier.stat.index() < self.entity_stats.len(),
                            "entity buff '{name}' modifies an unregistered entity stat"
                        );
                    }
                    self.check_pool_shift(&format!("entity buff '{name}'"), modifiers);
                }
                EntityEffect::Disable | EntityEffect::Conceal => {}
            }
        }
        // A buff that does nothing and ends on nothing is a name and no more;
        // one with an upkeep at least drains, and one with an interruption at
        // least marks that it was cut short.
        assert!(
            !buff.effects.is_empty()
                || matches!(buff.lasting, Lasting::Upkeep { .. })
                || !buff.interrupted_by.is_empty(),
            "entity buff '{name}' does nothing at all"
        );

        let id = EntityBuffId::from_index(self.entity_buff_defs.len());
        self.entity_buffs.insert(name, id);
        self.entity_buff_defs.push(buff);
        id
    }

    /// Returns `true` if `name` is a registered entity buff.
    pub fn has_entity_buff(&self, name: &str) -> bool {
        self.entity_buffs.contains_key(name)
    }

    /// Returns the [`EntityBuffId`] for the given entity buff name, or `None`
    /// if not registered.
    pub fn entity_buff(&self, name: &str) -> Option<EntityBuffId> {
        self.entity_buffs.get(name).copied()
    }

    /// Returns the entity buff definition for the given handle.
    pub fn entity_buff_def(&self, id: EntityBuffId) -> &EntityBuffDef {
        &self.entity_buff_defs[id.index()]
    }

    /// Returns the name the given entity buff is registered under, or `None`
    /// if the handle did not come from this registry.
    pub fn entity_buff_name(&self, id: EntityBuffId) -> Option<&str> {
        self.entity_buffs
            .iter()
            .find(|&(_, &buff)| buff == id)
            .map(|(name, _)| name.as_str())
    }

    /// Registers a player buff definition by name and returns its assigned
    /// [`PlayerBuffId`]. Ids are assigned in registration order, so identical
    /// content registered in the same order resolves to identical ids
    /// everywhere. Re-registering a name keeps the first definition and returns
    /// its existing id.
    ///
    /// Panics if `name` is empty.
    pub fn register_player_buff(
        &mut self,
        name: impl Into<String>,
        buff: PlayerBuffDef,
    ) -> PlayerBuffId {
        let name = name.into();
        assert!(!name.is_empty(), "player buff name must not be empty");

        if let Some(&id) = self.player_buffs.get(&name) {
            return id;
        }

        for modifiers in &buff.entity_modifiers {
            assert!(
                !modifiers.modifiers().is_empty(),
                "player buff '{name}' lays a set of no modifiers"
            );
            self.check_pool_shift(&format!("player buff '{name}'"), modifiers);
        }
        let id = PlayerBuffId::from_index(self.player_buff_defs.len());
        self.player_buffs.insert(name, id);
        self.player_buff_defs.push(buff);
        id
    }

    /// Returns `true` if `name` is a registered player buff.
    pub fn has_player_buff(&self, name: &str) -> bool {
        self.player_buffs.contains_key(name)
    }

    /// Returns the [`PlayerBuffId`] for the given player buff name, or `None`
    /// if not registered.
    pub fn player_buff(&self, name: &str) -> Option<PlayerBuffId> {
        self.player_buffs.get(name).copied()
    }

    /// Returns the player buff definition for the given handle.
    pub fn player_buff_def(&self, id: PlayerBuffId) -> &PlayerBuffDef {
        &self.player_buff_defs[id.index()]
    }

    /// Registers a projectile definition by name and returns its assigned
    /// [`ProjectileId`]. Ids are assigned in registration order, so identical content
    /// registered in the same order resolves to identical ids everywhere.
    /// Re-registering a name keeps the first definition and returns its existing id.
    ///
    /// Panics if `name` is empty.
    pub fn register_projectile(
        &mut self,
        name: impl Into<String>,
        projectile: ProjectileDef,
    ) -> ProjectileId {
        let name = name.into();
        assert!(!name.is_empty(), "projectile name must not be empty");

        if let Some(&id) = self.projectiles.get(&name) {
            return id;
        }

        let id = ProjectileId::from_index(self.projectile_defs.len());
        self.projectiles.insert(name, id);
        self.projectile_defs.push(projectile);
        id
    }

    /// Returns the [`ProjectileId`] for the given name, or `None` if not registered.
    pub fn projectile(&self, name: &str) -> Option<ProjectileId> {
        self.projectiles.get(name).copied()
    }

    /// Returns the name the given projectile is registered under, or `None` if the
    /// handle did not come from this registry.
    pub fn projectile_name(&self, id: ProjectileId) -> Option<&str> {
        self.projectiles
            .iter()
            .find(|&(_, &projectile)| projectile == id)
            .map(|(name, _)| name.as_str())
    }

    /// Returns the projectile definition for the given handle.
    pub fn projectile_def(&self, id: ProjectileId) -> &ProjectileDef {
        &self.projectile_defs[id.index()]
    }

    /// Registers a turret definition by name and returns its assigned
    /// [`TurretId`]. Ids are assigned in registration order, so identical content
    /// registered in the same order resolves to identical ids everywhere.
    /// Re-registering a name keeps the first definition and returns its existing id.
    ///
    /// Panics if `name` is empty.
    pub fn register_turret(&mut self, name: impl Into<String>, turret: TurretDef) -> TurretId {
        let name = name.into();
        assert!(!name.is_empty(), "turret name must not be empty");

        if let Some(&id) = self.turrets.get(&name) {
            return id;
        }

        let id = TurretId::new(self.turret_defs.len());
        self.turrets.insert(name, id);
        self.turret_defs.push(turret);
        id
    }

    /// Returns the name the given entity stat is registered under, or `None` if
    /// the handle did not come from this registry.
    pub fn entity_stat_name(&self, id: EntityStatId) -> Option<&str> {
        self.entity_stats
            .iter()
            .find(|&(_, &stat)| stat == id)
            .map(|(name, _)| name.as_str())
    }

    /// Returns the [`TurretId`] for the given name, or `None` if not registered.
    pub fn turret(&self, name: &str) -> Option<TurretId> {
        self.turrets.get(name).copied()
    }

    /// Returns the name the given turret is registered under, or `None` if the
    /// handle did not come from this registry.
    pub fn turret_name(&self, id: TurretId) -> Option<&str> {
        self.turrets
            .iter()
            .find(|&(_, &turret)| turret == id)
            .map(|(name, _)| name.as_str())
    }

    /// Returns the turret definition for the given handle.
    pub fn turret_def(&self, id: TurretId) -> &TurretDef {
        &self.turret_defs[id.index()]
    }

    /// Every weapon `def` carries: the body's own, then each turret's in mounted
    /// order.
    pub fn weapons_of<'a>(&'a self, def: &'a EntityTypeDef) -> impl Iterator<Item = &'a Weapon> {
        def.attack.iter().map(AttackDef::weapon).chain(
            def.turrets
                .iter()
                .map(|mount| self.turret_def(mount.turret()).weapon()),
        )
    }

    /// Every layer the weapons `def` carries can reach between them — the body's
    /// own and every turret's.
    pub fn targets_of(&self, def: &EntityTypeDef) -> LayerMask {
        self.weapons_of(def)
            .fold(LayerMask::EMPTY, |reach, weapon| reach | weapon.targets())
    }

    /// Whether `weapon`'s shots are sent to a place rather than after a body —
    /// the only kind of weapon that can be aimed at bare ground.
    pub fn weapon_aims_at_cells(&self, weapon: &Weapon) -> bool {
        match weapon.delivery() {
            Delivery::Projectile(projectile) => {
                self.projectile_def(projectile).aim() == Aim::Position
            }
            Delivery::Instant => false,
        }
    }

    /// Registers a skill definition by name and returns its assigned
    /// [`SkillId`]. Ids are assigned in registration order, so identical
    /// content registered in the same order resolves to identical ids
    /// everywhere. Re-registering a name keeps the first definition and
    /// returns its existing id.
    ///
    /// Panics if `name` is empty, the skill costs an unregistered resource
    /// kind, its effect references a buff this registry never minted, its
    /// watch detects on an unregistered layer, or it aims at or gathers no
    /// relation.
    pub fn register_skill(&mut self, name: impl Into<String>, skill: SkillDef) -> SkillId {
        let name = name.into();
        assert!(!name.is_empty(), "skill name must not be empty");
        match &skill.caster {
            SkillCaster::Entity {
                costs,
                casting,
                effect,
            } => {
                match effect.target() {
                    EntityCastTarget::Standing { whom, .. } => assert!(
                        !whom.relations.is_empty(),
                        "skill '{name}' aims at no relation"
                    ),
                    EntityCastTarget::Caster
                    | EntityCastTarget::Ground { .. }
                    | EntityCastTarget::Fallen { .. } => {}
                }
                // The least a number ever folds to: one content spells out is
                // that number, and a stat is the floor it was registered with.
                let least = |quantity: &Quantity| match quantity {
                    Quantity::Constant(value) => *value,
                    Quantity::Stat(stat) => self.entity_stat_def(*stat).floor(),
                };
                // A cast that lands on no tick at all never lands.
                if let Casting::Delayed { point, period, .. } = casting {
                    assert_whole(*point, &format!("skill '{name}' cast point"));
                    assert_whole(*period, &format!("skill '{name}' cast period"));
                    assert!(
                        least(point) > FixedU64::ZERO,
                        "skill '{name}' is cast over no time at all: an instant cast declares no `cast`, and a point read from a stat is held to that stat's floor"
                    );
                    assert!(
                        least(period) >= least(point),
                        "skill '{name}' frees its caster before the cast lands: {} < {}",
                        least(period),
                        least(point),
                    );
                }
                for cost in costs {
                    match cost {
                        Cost::Resources(resources) => {
                            for kind in resources.keys() {
                                assert!(
                                    self.has_resource(kind),
                                    "skill '{name}' costs unregistered resource kind '{kind}'"
                                );
                            }
                        }
                        // Whether the pool exists is the carrying type's
                        // business, checked when a type declares the skill
                        // (see [`Self::validate_skills`]).
                        Cost::Energy(_) | Cost::Health(_) => {}
                    }
                }
                match effect {
                    EntityCastEffect::ApplyBuff { buff, .. }
                    | EntityCastEffect::RemoveBuff { buff, .. } => {
                        assert!(
                            buff.index() < self.entity_buff_defs.len(),
                            "skill '{name}' references an unregistered entity buff"
                        )
                    }
                    EntityCastEffect::Damage { .. } | EntityCastEffect::Heal { .. } => {}
                    EntityCastEffect::ChangeOwner { whom, .. } => assert!(
                        !whom.relations.contains(Relation::Own),
                        "skill '{name}' hands an entity to the player who owns it: an owner change names no 'own'"
                    ),
                    EntityCastEffect::Field { field, .. } => assert!(
                        field.index() < self.field_defs.len(),
                        "skill '{name}' acts on an unregistered field"
                    ),
                    EntityCastEffect::Watch {
                        duration,
                        detection,
                        ..
                    } => {
                        assert_whole(*duration, &format!("skill '{name}' watch duration"));
                        assert!(
                            least(duration) > FixedU64::ZERO,
                            "skill '{name}' watches for no time at all"
                        );
                        self.validate_detection(&format!("skill '{name}'"), *detection);
                    }
                    EntityCastEffect::Summon {
                        at,
                        entity_type,
                        count,
                        placement,
                        within,
                        arrives,
                        ..
                    } => {
                        let summoned = self.defs.get(entity_type.index()).unwrap_or_else(|| {
                            panic!("skill '{name}' summons an unregistered entity type")
                        });
                        assert!(
                            summoned.location.is_some(),
                            "skill '{name}' summons '{}', which stands nowhere",
                            summoned.name
                        );
                        assert!(
                            !summoned.is_remains(),
                            "skill '{name}' summons '{}', which is remains: a cast raises something from a body, it does not lay one",
                            summoned.name
                        );
                        assert_whole(*count, &format!("skill '{name}' summon count"));
                        // A count read from a stat is truncated: a floor under
                        // one may summon nobody.
                        assert!(
                            least(count) >= FixedU64::ONE,
                            "skill '{name}' summons nothing at all"
                        );
                        // One aimed cell anchors one body; the caster's own
                        // footprint, or a standing body's not raised over, is
                        // no cell to stand on.
                        match placement {
                            SummonPlacement::Exact => {
                                assert!(
                                    *count == Quantity::Constant(FixedU64::ONE),
                                    "skill '{name}' summons '{}' exactly in a count other than one",
                                    summoned.name
                                );
                                assert!(
                                    !matches!(at, SummonAt::Caster),
                                    "skill '{name}' summons '{}' exactly on its caster",
                                    summoned.name
                                );
                                assert!(
                                    !matches!(at, SummonAt::Standing { .. })
                                        || summoned.overbuilds.is_some(),
                                    "skill '{name}' summons '{}' exactly on a standing body it is not raised over",
                                    summoned.name
                                );
                            }
                            SummonPlacement::Nearby => {}
                        }
                        // A tunnel end has one other end: a summon of several
                        // would leave all but one unbound.
                        match summoned.gateway().map(GatewayDef::joins) {
                            Some(Joins::Tunnel(_)) => assert!(
                                *count == Quantity::Constant(FixedU64::ONE),
                                "skill '{name}' summons tunnel end '{}' in a count other than one",
                                summoned.name
                            ),
                            Some(Joins::Network(_)) | None => {}
                        }
                        match arrives {
                            SummonArrival::Standing => {}
                            SummonArrival::Rising => {
                                assert!(
                                    summoned.rise.is_some(),
                                    "skill '{name}' summons '{}' rising, but it declares no rise",
                                    summoned.name
                                );
                                assert!(
                                    summoned.annex.is_none(),
                                    "skill '{name}' summons '{}' rising, but it is an annex",
                                    summoned.name
                                );
                            }
                        }
                        for rule in within {
                            assert!(
                                self.field_name(rule.field()).is_some(),
                                "skill '{name}' summons within an unregistered field"
                            );
                            self.check_spreads_on(
                                &format!("skill '{name}' summons '{}' within", summoned.name),
                                rule.field(),
                                summoned,
                            );
                        }
                        let field_name = |field| {
                            self.field_name(field)
                                .expect("a placement rule reads a registered field")
                        };
                        if let Some(field) = contradicted_field(within, within) {
                            panic!(
                                "skill '{name}' summons only where '{}' covers it and only where it does not",
                                field_name(field)
                            );
                        }
                        if let Some(field) = contradicted_field(within, &summoned.field_placement) {
                            panic!(
                                "skill '{name}' summons '{}' only where '{}' covers it, but '{}' may not be placed on it",
                                summoned.name,
                                field_name(field),
                                summoned.name
                            );
                        }
                        if let Some(field) = contradicted_field(&summoned.field_placement, within) {
                            panic!(
                                "skill '{name}' summons '{}' only where '{}' does not cover it, but '{}' may be placed only on it",
                                summoned.name,
                                field_name(field),
                                summoned.name
                            );
                        }
                    }
                    EntityCastEffect::Relocate { journey, .. } => {
                        if let Some(gathering) = journey.gathering() {
                            assert!(
                                !gathering.relations.is_empty(),
                                "skill '{name}' gathers no relation"
                            );
                            match gathering.count {
                                Count::AtMost(count) => {
                                    assert_whole(count, &format!("skill '{name}' gathering count"));
                                    assert!(
                                        least(&count) >= FixedU64::ONE,
                                        "skill '{name}' relocates nobody at all"
                                    );
                                }
                                Count::All => {}
                            }
                        }
                    }
                }
            }
            SkillCaster::Player { price, effect } => {
                for kind in price.keys() {
                    assert!(
                        self.has_resource(kind),
                        "skill '{name}' costs unregistered resource kind '{kind}'"
                    );
                }
                match effect {
                    PlayerCastEffect::ApplyBuff(buff) | PlayerCastEffect::RemoveBuff(buff) => {
                        assert!(
                            buff.index() < self.player_buff_defs.len(),
                            "skill '{name}' references an unregistered player buff"
                        )
                    }
                }
                // A player cast has no acting entity, so there is nothing for
                // an actor-scoped requirement to be asked of.
                assert!(
                    skill
                        .requires
                        .iter()
                        .all(|entry| matches!(entry.scope(), Scope::Player)),
                    "player-cast skill '{name}' requires something of an acting entity"
                );
            }
        }

        if let Some(&id) = self.skills.get(&name) {
            return id;
        }

        let id = SkillId::from_index(self.skill_defs.len());
        self.skills.insert(name, id);
        self.skill_defs.push(skill);
        id
    }

    /// Returns `true` if `name` is a registered skill.
    pub fn has_skill(&self, name: &str) -> bool {
        self.skills.contains_key(name)
    }

    /// Returns the [`SkillId`] for the given skill name, or `None` if not
    /// registered.
    pub fn skill(&self, name: &str) -> Option<SkillId> {
        self.skills.get(name).copied()
    }

    /// Returns the name the given skill is registered under, or `None` if the
    /// handle did not come from this registry.
    pub fn skill_name(&self, id: SkillId) -> Option<&str> {
        self.skills
            .iter()
            .find(|&(_, &skill)| skill == id)
            .map(|(name, _)| name.as_str())
    }

    /// Returns the skill definition for the given handle, or `None` if the
    /// handle did not come from this registry.
    pub fn skill_def(&self, id: SkillId) -> Option<&SkillDef> {
        self.skill_defs.get(id.index())
    }

    /// Returns every registered skill with its handle, in ascending name order.
    pub fn skills(&self) -> impl Iterator<Item = (&str, SkillId)> {
        self.skills.iter().map(|(name, &id)| (name.as_str(), id))
    }

    /// Registers a research definition by name and returns its assigned
    /// [`ResearchId`]. Ids are assigned in registration order, so identical
    /// content registered in the same order resolves to identical ids
    /// everywhere. Re-registering a name keeps the first definition and
    /// returns its existing id.
    ///
    /// The research's requirements are forward references, validated by
    /// [`validate`](Self::validate) once all content is registered.
    ///
    /// Panics if `name` is empty, the research costs an unregistered resource
    /// kind, or it applies a buff this registry never minted.
    pub fn register_research(
        &mut self,
        name: impl Into<String>,
        research: ResearchDef,
    ) -> ResearchId {
        let name = name.into();
        assert!(!name.is_empty(), "research name must not be empty");

        for kind in research.price.keys() {
            assert!(
                self.has_resource(kind),
                "research '{name}' costs unregistered resource kind '{kind}'"
            );
        }
        if let Some(buff) = research.buff {
            assert!(
                buff.index() < self.player_buff_defs.len(),
                "research '{name}' references an unregistered player buff"
            );
        }

        if let Some(&id) = self.researches.get(&name) {
            return id;
        }

        let id = ResearchId::from_index(self.research_defs.len());
        self.researches.insert(name, id);
        self.research_defs.push(research);
        id
    }

    /// Returns `true` if `name` is a registered research.
    pub fn has_research(&self, name: &str) -> bool {
        self.researches.contains_key(name)
    }

    /// Returns the [`ResearchId`] for the given research name, or `None` if
    /// not registered.
    pub fn research(&self, name: &str) -> Option<ResearchId> {
        self.researches.get(name).copied()
    }

    /// Returns the research definition for the given handle, or `None` if the
    /// handle did not come from this registry.
    pub fn research_def(&self, id: ResearchId) -> Option<&ResearchDef> {
        self.research_defs.get(id.index())
    }

    /// Returns the name the given research is registered under, or `None` if
    /// the handle did not come from this registry.
    pub fn research_name(&self, id: ResearchId) -> Option<&str> {
        self.researches
            .iter()
            .find(|&(_, &research)| research == id)
            .map(|(name, _)| name.as_str())
    }

    /// Returns every registered research with its handle, in ascending name
    /// order.
    pub fn researches(&self) -> impl Iterator<Item = (&str, ResearchId)> {
        self.researches
            .iter()
            .map(|(name, &id)| (name.as_str(), id))
    }

    /// Registers a terrain (land, shallow water, …) and returns its assigned
    /// [`TerrainId`].
    ///
    /// Ids are assigned in registration order, so identical content registered
    /// in the same order resolves to identical ids everywhere.
    ///
    /// Panics if `name` is empty, the terrain is already registered, or all
    /// terrain ids are already assigned.
    pub fn register_terrain(&mut self, name: impl Into<String>) -> TerrainId {
        let name = name.into();

        assert!(!name.is_empty(), "terrain name must not be empty");
        assert!(
            !self.terrains.contains_key(&name),
            "terrain '{name}' is already registered"
        );
        let bit = u32::try_from(self.terrains.len()).unwrap();
        assert!(
            bit < u32::BITS,
            "all {} terrain ids are already assigned",
            u32::BITS
        );
        let id = TerrainId::new(1 << bit);
        self.terrains.insert(name, id);
        id
    }

    /// Returns `true` if `name` is a registered terrain.
    pub fn has_terrain(&self, name: &str) -> bool {
        self.terrains.contains_key(name)
    }

    /// Returns the id assigned to the given terrain name, or `None` if not
    /// registered.
    pub fn terrain(&self, name: &str) -> Option<TerrainId> {
        self.terrains.get(name).copied()
    }

    /// Returns every registered terrain with its assigned id, in ascending
    /// name order.
    pub fn terrains(&self) -> impl Iterator<Item = (&str, TerrainId)> {
        self.terrains.iter().map(|(name, &id)| (name.as_str(), id))
    }

    /// Returns the mask of every registered terrain.
    pub fn registered_terrains(&self) -> TerrainMask {
        self.terrains
            .values()
            .fold(TerrainMask::EMPTY, |mask, &terrain| mask | terrain)
    }

    /// Registers a domain (ground, naval, air, …) and returns its assigned
    /// [`DomainId`]. Ids are assigned in registration order.
    ///
    /// Its layer and terrains must be registered first.
    ///
    /// Panics if `name` is empty, the domain is already registered, its layer
    /// is unregistered, it names an unregistered terrain, or its cliff crossing
    /// does not suit its layer: a layer spanning levels needs one, a layer at
    /// one level has none.
    pub fn register_domain(&mut self, name: impl Into<String>, domain: DomainDef) -> DomainId {
        let name = name.into();
        assert!(!name.is_empty(), "domain name must not be empty");
        assert!(
            !self.domains.contains_key(&name),
            "domain '{name}' is already registered"
        );
        assert!(
            self.registered_layers() & domain.layer() != LayerMask::EMPTY,
            "domain '{name}' is in unregistered layer {}",
            domain.layer()
        );
        self.validate_terrains(&format!("domain '{name}'"), domain.terrains());
        let level = self.layer_def(domain.layer()).level();
        match (level, domain.cliff_crossing()) {
            (LayerLevel::At(_), None)
            | (LayerLevel::Range { .. }, Some(CliffCrossing::Ramp | CliffCrossing::Cross)) => {}
            (LayerLevel::At(_), Some(CliffCrossing::Ramp | CliffCrossing::Cross)) => panic!(
                "domain '{name}' says how it crosses cliffs, but its layer is at the one level {level}"
            ),
            (LayerLevel::Range { .. }, None) => panic!(
                "domain '{name}' must say how it crosses cliffs: its layer spans levels {level}"
            ),
        }

        let id = DomainId::from_index(self.domain_defs.len());
        self.domains.insert(name, id);
        self.domain_defs.push(domain);
        id
    }

    /// Returns the [`DomainId`] for the given domain name, or `None` if not
    /// registered.
    pub fn domain(&self, name: &str) -> Option<DomainId> {
        self.domains.get(name).copied()
    }

    /// Returns the definition of a registered domain.
    ///
    /// Panics if `id` was not minted by this registry.
    pub fn domain_def(&self, id: DomainId) -> &DomainDef {
        &self.domain_defs[id.index()]
    }

    /// Registers a field kind (creep, power, …) by name and returns its
    /// assigned [`FieldId`]. Ids are assigned in registration order, so
    /// identical content registered in the same order resolves to identical
    /// ids everywhere.
    ///
    /// The terrains it lies on and the layers it spreads on must be registered
    /// first.
    ///
    /// Panics if `name` is empty, the field is already registered, it names an
    /// unregistered terrain, spreads on an unregistered layer, detects on an
    /// unregistered layer, or watches for or blocks the sight of no relation.
    pub fn register_field(&mut self, name: impl Into<String>, field: FieldDef) -> FieldId {
        let name = name.into();
        assert!(!name.is_empty(), "field name must not be empty");
        assert!(
            !self.fields.contains_key(&name),
            "field '{name}' is already registered"
        );
        self.validate_terrains(&format!("field '{name}'"), field.terrains());
        let unregistered = field.spreads_on() & !self.registered_layers();
        assert!(
            unregistered == LayerMask::EMPTY,
            "field '{name}' spreads on unregistered layers {unregistered}"
        );
        self.validate_detection(&format!("field '{name}'"), field.detection());
        if let Some(watch) = field.watches() {
            assert!(
                !watch.of().is_empty(),
                "field '{name}' watches for no relation"
            );
        }
        if let Some(block) = field.blocks_sight() {
            assert!(
                !block.of().is_empty(),
                "field '{name}' blocks no relation's sight"
            );
        }

        let id = FieldId::from_index(self.field_defs.len());
        self.fields.insert(name, id);
        self.field_defs.push(field);
        id
    }

    /// Returns the [`FieldId`] for the given field name, or `None` if not
    /// registered.
    pub fn field(&self, name: &str) -> Option<FieldId> {
        self.fields.get(name).copied()
    }

    /// Returns the name the given field is registered under, or `None` if the
    /// handle did not come from this registry.
    pub fn field_name(&self, id: FieldId) -> Option<&str> {
        self.fields
            .iter()
            .find(|&(_, &field)| field == id)
            .map(|(name, _)| name.as_str())
    }

    /// Returns the field definition for the given handle.
    ///
    /// Panics if the handle did not come from this registry.
    pub fn field_def(&self, id: FieldId) -> &FieldDef {
        &self.field_defs[id.index()]
    }

    /// Every registered field handle, in registration order.
    pub fn field_ids(&self) -> impl Iterator<Item = FieldId> {
        (0..self.field_defs.len()).map(FieldId::from_index)
    }

    /// Registers a network under `name` and returns its
    /// assigned [`NetworkId`]. Ids are assigned in registration order, so
    /// identical content registered in the same order resolves to identical
    /// ids everywhere.
    ///
    /// Panics if `name` is empty, the network is already registered, it holds
    /// no cargo at all, or its boarding is not its owner's own, its owner's
    /// side, or every relation.
    pub fn register_network(&mut self, name: impl Into<String>, network: NetworkDef) -> NetworkId {
        let name = name.into();
        assert!(!name.is_empty(), "network name must not be empty");
        assert!(
            !self.networks.contains_key(&name),
            "network '{name}' is already registered"
        );
        assert!(
            network.capacity() > 0,
            "network '{name}' holds nothing at all"
        );
        let boarding = network.boarding();
        assert!(
            boarding == Relation::Own.into()
                || boarding == Relations::FRIENDLY
                || boarding == Relations::EVERY,
            "network '{name}' links gateways by owner, so it admits its owner's own, its owner's side (own and ally), or every relation"
        );

        let id = NetworkId::from_index(self.network_defs.len());
        self.networks.insert(name, id);
        self.network_defs.push(network);
        id
    }

    /// Returns the [`NetworkId`] for the given network name, or `None` if not
    /// registered.
    pub fn network(&self, name: &str) -> Option<NetworkId> {
        self.networks.get(name).copied()
    }

    /// Returns the name the given network is registered under, or `None` if
    /// the handle did not come from this registry.
    pub fn network_name(&self, id: NetworkId) -> Option<&str> {
        self.networks
            .iter()
            .find(|&(_, &network)| network == id)
            .map(|(name, _)| name.as_str())
    }

    /// Returns the network definition for the given handle.
    ///
    /// Panics if the handle did not come from this registry.
    pub fn network_def(&self, id: NetworkId) -> &NetworkDef {
        &self.network_defs[id.index()]
    }

    /// Registers a tunnel under `name` and returns its assigned [`TunnelId`]. Ids
    /// are assigned in registration order, so identical content registered in
    /// the same order resolves to identical ids everywhere.
    ///
    /// Panics if `name` is empty, the tunnel is already registered, it holds
    /// no cargo at all, or it admits neither its owner's own nor allies.
    pub fn register_tunnel(&mut self, name: impl Into<String>, tunnel: TunnelDef) -> TunnelId {
        let name = name.into();
        assert!(!name.is_empty(), "tunnel name must not be empty");
        assert!(
            !self.tunnels.contains_key(&name),
            "tunnel '{name}' is already registered"
        );
        match tunnel.passage() {
            Passage::Held { capacity, .. } => {
                assert!(capacity > 0, "tunnel '{name}' holds nothing at all")
            }
            Passage::Crosses => {}
        }
        assert!(
            tunnel.boarding().intersects(Relations::FRIENDLY),
            "tunnel '{name}' admits neither its owner's own nor allies"
        );

        let id = TunnelId::from_index(self.tunnel_defs.len());
        self.tunnels.insert(name, id);
        self.tunnel_defs.push(tunnel);
        id
    }

    /// Returns the [`TunnelId`] for the given tunnel name, or `None` if not
    /// registered.
    pub fn tunnel(&self, name: &str) -> Option<TunnelId> {
        self.tunnels.get(name).copied()
    }

    /// Returns the name the given tunnel is registered under, or `None` if the
    /// handle did not come from this registry.
    pub fn tunnel_name(&self, id: TunnelId) -> Option<&str> {
        self.tunnels
            .iter()
            .find(|&(_, &tunnel)| tunnel == id)
            .map(|(name, _)| name.as_str())
    }

    /// Returns the tunnel definition for the given handle.
    ///
    /// Panics if the handle did not come from this registry.
    pub fn tunnel_def(&self, id: TunnelId) -> &TunnelDef {
        &self.tunnel_defs[id.index()]
    }

    /// Whether what `joins` names holds the bodies that enter it.
    ///
    /// Panics if its handle did not come from this registry.
    pub fn joins_hold(&self, joins: Joins) -> bool {
        match joins {
            Joins::Network(_) => true,
            Joins::Tunnel(tunnel) => match self.tunnel_def(tunnel).passage() {
                Passage::Held { .. } => true,
                Passage::Crosses => false,
            },
        }
    }

    /// Every field whose detection reveals something, with the layers it
    /// reveals, in registration order.
    pub fn detecting_fields(&self) -> impl Iterator<Item = (FieldId, LayerMask)> + '_ {
        self.field_defs
            .iter()
            .enumerate()
            .filter_map(|(index, field)| match field.detection() {
                Detection::Blind => None,
                Detection::Reveals(layers) => Some((FieldId::from_index(index), layers)),
            })
    }

    /// Returns the mask of every registered navigation layer.
    pub fn registered_layers(&self) -> LayerMask {
        self.layers
            .values()
            .fold(LayerMask::EMPTY, |mask, &id| mask | id)
    }

    /// The layers `relief_blocks` names for layer `name`, being registered as
    /// `id` at `level`: its own name, or layers registered before it and below
    /// it, on a layer spanning levels.
    fn resolve_relief_blocks(
        &self,
        name: &str,
        id: LayerId,
        level: LayerLevel,
        relief_blocks: &[&str],
    ) -> LayerMask {
        match level {
            LayerLevel::At(_) => assert!(
                relief_blocks.is_empty(),
                "layer '{name}' is at one level everywhere and has no relief to block sight"
            ),
            LayerLevel::Range { .. } => {}
        }
        relief_blocks
            .iter()
            .fold(LayerMask::EMPTY, |mask, &blocked| {
                if blocked == name {
                    return mask | id;
                }
                let other = self.layer(blocked).unwrap_or_else(|| {
                    panic!(
                        "layer '{name}' blocks the sight of layer '{blocked}', which is not \
                         registered; register a lower layer first"
                    )
                });
                assert!(
                    self.layer_def(other).level().below(level),
                    "layer '{name}' blocks the sight of layer '{blocked}', which is not below it"
                );
                mask | other
            })
    }

    /// Checks that the definition has the mandatory location properties.
    fn validate_location(&self, def: &EntityTypeDef) {
        assert!(
            def.location.is_some(),
            "entity type '{}' has no location",
            def.name
        );
        // A mover's footprint must be square. Under the cell model the
        // footprint is the body: clearance is one number per mover and the
        // crowd ladder compares footprints as interchangeable — both hold for
        // a square and neither for an oblong, which would additionally need a
        // rule for whether the footprint turns with the mover.
        assert!(
            !def.can_move()
                || def
                    .location
                    .is_some_and(|l| l.size().width == l.size().height),
            "entity type '{}' moves but has a non-square footprint",
            def.name
        );
        // A mover walks as a body on the claim plane: the static plane holds
        // what stays where the map has it.
        let occupancy = def
            .location
            .expect("checked above: the type has a location")
            .occupancy();
        match (def.movement, occupancy) {
            (Some(_), Occupancy::Static) => {
                panic!("entity type '{}' moves but is static", def.name)
            }
            (Some(_), Occupancy::Claim(Outline::Cells | Outline::Circle { .. }))
            | (
                None,
                Occupancy::Static | Occupancy::Claim(Outline::Cells | Outline::Circle { .. }),
            ) => {}
        }
        if let Some(movement) = def.movement {
            match movement.precedence() {
                Precedence::Level(level) => require_stat_carried(def, level, || {
                    format!(
                        "entity type '{}' ranks by a precedence read from a stat it does not \
                         declare",
                        def.name
                    )
                }),
                Precedence::Absolute => {}
            }
        }
    }

    /// Checks each transition a type offers: the destination is registered and
    /// reachable across the footprint change, the requirements resolve, and the
    /// pools the costs draw from exist.
    ///
    /// Runs in [`validate`](Self::validate) rather than at registration, because
    /// transitions may be circular: two forms can each name the other, so
    /// neither could be registered first.
    fn validate_morphs(&self, def: &EntityTypeDef) {
        for morph in &def.morphs {
            let owner = format!(
                "entity type '{}' morphing into '{}'",
                def.name,
                morph.into_type()
            );
            let into = self
                .entity(morph.into_type())
                .unwrap_or_else(|| panic!("{owner} names a type that is not registered"));
            assert!(
                !into.is_remains(),
                "{owner} names remains, which only a death may leave"
            );
            match morph.placement() {
                MorphPlacement::Nearby => assert!(
                    into.can_move(),
                    "{owner} lands nearby, which only a form that can move does"
                ),
                // A reservation holds the cells the form will claim, so a
                // form that claims none has nothing to hold ahead.
                MorphPlacement::Reserve => assert!(
                    into.location
                        .is_some_and(|location| location.solidity().claims_cells()),
                    "{owner} reserves its ground, which a form claiming no cells cannot hold"
                ),
                MorphPlacement::Revalidate => {}
            }
            self.validate_requires(&owner, morph.requires());
            assert_whole(morph.time(), &format!("{owner} time"));
            // A time read from a stat the type never declares would silently
            // mean an instant change — the same validates-but-lies class as a
            // cost without its pool.
            if let Quantity::Stat(stat) = morph.time() {
                assert!(
                    def.base_stat(stat).is_some(),
                    "{owner} reads its time from a stat the type does not carry"
                );
            }
            if let Some(via) = morph.via_type() {
                assert!(
                    via != def.name && via != morph.into_type(),
                    "{owner} wears a form that is one of its own ends"
                );
                let interim = self
                    .entity(via)
                    .unwrap_or_else(|| panic!("{owner} wears a form that is not registered"));
                assert!(
                    !interim.is_remains(),
                    "{owner} wears remains, which only a death may leave"
                );
                // The interim form stands exactly where the origin stood, so
                // entering and leaving it moves nothing on the grid; whether
                // it holds those cells is its own.
                if let (Some(from), Some(worn)) = (def.location, interim.location) {
                    assert!(
                        from.size() == worn.size()
                            && from.span() == worn.span()
                            && from.occupies() == worn.occupies(),
                        "{owner} wears a form whose footprint differs from its own"
                    );
                    let (own, worn_terrains) =
                        (self.domain_terrains(&from), self.domain_terrains(&worn));
                    assert!(
                        own & worn_terrains == own,
                        "{owner} wears a form whose domain refuses terrain its own takes"
                    );
                }
                // The time is read while the interim form is worn.
                if let Quantity::Stat(stat) = morph.time() {
                    assert!(
                        interim.base_stat(stat).is_some(),
                        "{owner} reads its time from a stat the form it wears does not carry"
                    );
                }
            }
            // Each pool a landing names is one the form landed on has and a
            // form the change leaves had: a carry needs a value to carry and
            // somewhere to put it. A pool the interim form lacks lands from
            // what the origin held.
            let left: Vec<&str> = morph
                .via_type()
                .into_iter()
                .chain([def.name.as_str()])
                .collect();
            self.check_carried(
                &owner,
                "landing",
                &left,
                morph.into_type(),
                morph.land_pool_carry().map(|(pool, _)| pool),
            );
            match morph.course() {
                MorphCourse::Direct { .. } => {}
                MorphCourse::Via {
                    form,
                    enter_pool_carry,
                    interrupted,
                } => {
                    self.check_carried(
                        &owner,
                        "entering",
                        &[def.name.as_str()],
                        form,
                        enter_pool_carry.keys().copied(),
                    );
                    match interrupted {
                        ViaInterrupted::Reverts(revert) => {
                            self.check_carried(
                                &owner,
                                "revert",
                                &[form, def.name.as_str()],
                                &def.name,
                                revert.keys().copied(),
                            );
                        }
                        ViaInterrupted::Dies => {}
                    }
                }
            }
            for cost in morph.costs() {
                match cost {
                    Cost::Resources(resources) => {
                        for kind in resources.keys() {
                            assert!(
                                self.has_resource(kind),
                                "{owner} costs unregistered resource kind '{kind}'"
                            );
                        }
                    }
                    Cost::Energy(_) => assert!(
                        def.has_pool(PoolId::ENERGY),
                        "{owner} has an energy cost but no energy pool"
                    ),
                    Cost::Health(_) => assert!(
                        def.has_pool(PoolId::HEALTH),
                        "{owner} has a health cost but no health pool"
                    ),
                }
            }
        }
    }

    /// Checks that a type's delivery configuration is usable: a blast must reach
    /// registered layers.
    ///
    /// That only an attacker delivers anything at all needs no check: the
    /// delivery and the blast are parts of the weapon, so a type without one
    /// cannot state either.
    fn validate_delivery(&self, def: &EntityTypeDef) {
        for weapon in self.weapons_of(def) {
            if let Some(splash) = weapon.splash() {
                let unregistered = splash.layers() & !self.registered_layers();
                assert!(
                    unregistered == LayerMask::EMPTY,
                    "entity type '{}' splashes onto unregistered layers {unregistered}",
                    def.name
                );
                // The bands are read off the shooter when the shot is released.
                let core = match splash.core().0 {
                    Area::Around(quantity) => Some(quantity),
                    Area::Inside => None,
                };
                for quantity in core
                    .into_iter()
                    .chain(splash.rings().map(|(width, _)| width))
                {
                    require_stat_carried(def, quantity, || {
                        format!(
                            "entity type '{}' reads a splash band from a stat it does not carry",
                            def.name
                        )
                    });
                }
            }
        }

        for (mask, what) in [
            ((def.can_attack()).then(|| self.targets_of(def)), "targets"),
            (def.targetable, "is targetable on"),
        ] {
            let Some(mask) = mask else { continue };
            let unregistered = mask & !self.registered_layers();
            assert!(
                unregistered == LayerMask::EMPTY,
                "entity type '{}' {what} unregistered layers {unregistered}",
                def.name
            );
        }
    }

    /// Checks that every skill the type carries is entity-cast and can be paid
    /// for: each pool cost draws from the caster, so the type must have the
    /// pools its skills spend from.
    fn validate_skills(&self, def: &EntityTypeDef) {
        for &skill in &def.skills {
            let skill_def = self
                .skill_def(skill)
                .expect("a declared skill id must come from this registry");
            let costs = match &skill_def.caster {
                SkillCaster::Entity { costs, .. } => costs,
                SkillCaster::Player { .. } => panic!(
                    "entity type '{}' declares player-cast skill '{}'",
                    def.name,
                    self.skill_name(skill).unwrap_or("<unregistered>"),
                ),
            };
            // Every number a cast reads from a stat is read off whoever casts,
            // so the caster must carry it: a reach it cannot read could never
            // be closed, and a cast it cannot time would never land.
            if let SkillCaster::Entity {
                casting, effect, ..
            } = &skill_def.caster
            {
                let message = |what: &str| {
                    format!(
                        "entity type '{}' has skill '{}' reading its {what} from a stat it does not carry",
                        def.name,
                        self.skill_name(skill).unwrap_or("<unregistered>"),
                    )
                };
                let require = |quantity: Quantity, what: &str| {
                    require_stat_carried(def, quantity, || message(what))
                };
                let require_area =
                    |area: Area, what: &str| require_area_stat_carried(def, area, || message(what));
                match effect.target() {
                    EntityCastTarget::Ground { reach }
                    | EntityCastTarget::Standing { reach, .. }
                    | EntityCastTarget::Fallen { reach, .. } => match reach {
                        Reach::Within(area) => require_area(area, "reach"),
                        Reach::Wherever => {}
                    },
                    EntityCastTarget::Caster => {}
                }
                match effect {
                    EntityCastEffect::Watch { area, duration, .. } => {
                        require_area(*area, "watch area");
                        require(*duration, "watch duration");
                    }
                    EntityCastEffect::Field { area, .. } => require_area(*area, "field area"),
                    EntityCastEffect::Summon { count, .. } => require(*count, "summon count"),
                    EntityCastEffect::Relocate { journey, .. } => {
                        if let Some(gathering) = journey.gathering() {
                            require_area(gathering.area, "gathering area");
                            match gathering.count {
                                Count::AtMost(count) => require(count, "gathering count"),
                                Count::All => {}
                            }
                        }
                    }
                    EntityCastEffect::ApplyBuff { .. }
                    | EntityCastEffect::RemoveBuff { .. }
                    | EntityCastEffect::Damage { .. }
                    | EntityCastEffect::Heal { .. }
                    | EntityCastEffect::ChangeOwner { .. } => {}
                }
                match casting {
                    Casting::Delayed { point, period, .. } => {
                        require(*point, "cast point");
                        require(*period, "cast period");
                        // Registration held the two to each other by the least
                        // either can fold to; here the carrier's own numbers
                        // are known, so the relation is held to what it would
                        // actually cast at.
                        let authored = |quantity: Quantity| match quantity {
                            Quantity::Constant(value) => Some(value),
                            Quantity::Stat(stat) => def.base_stat(stat),
                        };
                        if let (Some(point), Some(period)) = (authored(*point), authored(*period)) {
                            assert!(
                                period >= point,
                                "entity type '{}' casts '{}' over {point} ticks but is freed after {period}",
                                def.name,
                                self.skill_name(skill).unwrap_or("<unregistered>"),
                            );
                        }
                    }
                    Casting::Transient | Casting::Instant => {}
                }
            }
            for cost in costs {
                match cost {
                    // Kinds were checked when the skill was registered; the
                    // stockpile is the owner's, not the type's, so there is
                    // nothing type-level left to require.
                    Cost::Resources(_) => {}
                    Cost::Energy(_) => assert!(
                        def.has_pool(PoolId::ENERGY),
                        "entity type '{}' has skill '{}' with an energy cost but no energy pool",
                        def.name,
                        self.skill_name(skill).unwrap_or("<unregistered>"),
                    ),
                    Cost::Health(_) => assert!(
                        def.has_pool(PoolId::HEALTH),
                        "entity type '{}' has skill '{}' with a health cost but no health pool",
                        def.name,
                        self.skill_name(skill).unwrap_or("<unregistered>"),
                    ),
                }
            }
            // A buff a self-cast puts on the caster draws its upkeep from the
            // caster's own pools, so the caster must have them; a buff cast on
            // something else draws from whatever it lands on, which only the
            // cast can know.
            if let Some(buff) = skill_def
                .entity_effect()
                .and_then(EntityCastEffect::buff_on_caster)
                && let Lasting::Upkeep { costs: upkeep, .. } =
                    &self.entity_buff_defs[buff.index()].lasting
            {
                for cost in upkeep {
                    match cost {
                        Cost::Resources(_) => {}
                        Cost::Energy(_) => assert!(
                            def.has_pool(PoolId::ENERGY),
                            "entity type '{}' has skill '{}' keeping up a buff from energy but no energy pool",
                            def.name,
                            self.skill_name(skill).unwrap_or("<unregistered>"),
                        ),
                        Cost::Health(_) => assert!(
                            def.has_pool(PoolId::HEALTH),
                            "entity type '{}' has skill '{}' keeping up a buff from health but no health pool",
                            def.name,
                            self.skill_name(skill).unwrap_or("<unregistered>"),
                        ),
                    }
                }
            }
        }
    }

    /// Checks that every field the type projects, reads for placement or
    /// warp-in, or answers to was minted by this registry, that neither its
    /// placement nor its warp-in rules both require and forbid a field, that
    /// every field-effect modifier targets a registered entity stat, and that
    /// its placement rules, field effects and sight blocker each name some
    /// relation.
    fn validate_fields(&self, def: &EntityTypeDef) {
        let known = |field: FieldId| field.index() < self.field_defs.len();
        for placement in &def.field_placement {
            match placement {
                FieldPlacement::Requires { of, .. } => assert!(
                    !of.is_empty(),
                    "entity type '{}' requires a field laid by no relation",
                    def.name
                ),
                FieldPlacement::Forbids { .. } => {}
            }
        }
        for effect in &def.field_effects {
            assert!(
                !effect.of().is_empty(),
                "entity type '{}' takes a field effect from no relation",
                def.name
            );
        }
        if let Some(block) = def.blocks_sight {
            assert!(
                !block.of().is_empty(),
                "entity type '{}' blocks no relation's sight",
                def.name
            );
        }
        for source in &def.field_sources {
            assert!(
                known(source.field()),
                "entity type '{}' projects an unregistered field",
                def.name
            );
            let require = |area: Area, what: &str| {
                require_area_stat_carried(def, area, || {
                    format!(
                        "entity type '{}' reads its field {what} from a stat it does not carry",
                        def.name
                    )
                })
            };
            require(source.area(), "area");
            match source.growth() {
                FieldGrowth::Gradual { starts_at, .. } => {
                    require(starts_at, "growth start");
                    assert!(
                        !starts_at.known_beyond(source.area()),
                        "entity type '{}' starts a field beyond its area",
                        def.name
                    );
                }
                FieldGrowth::Instant => {}
            }
            match source.while_rising() {
                Emission::Full | Emission::Held(_) => assert!(
                    def.rise.is_some(),
                    "entity type '{}' projects a field while rising but never rises",
                    def.name
                ),
                Emission::Nothing => {}
            }
            for (emission, when) in [
                (source.while_rising(), "rising"),
                (source.while_disabled(), "disabled"),
            ] {
                match emission {
                    Emission::Held(held) => {
                        require(held, "held area");
                        assert!(
                            !held.known_beyond(source.area()),
                            "entity type '{}' projects a field beyond its area while {when}",
                            def.name
                        );
                    }
                    Emission::Full | Emission::Nothing => {}
                }
            }
        }
        for rule in &def.field_placement {
            assert!(
                known(rule.field()),
                "entity type '{}' reads an unregistered field for placement",
                def.name
            );
            self.check_spreads_on(
                &format!("entity type '{}' is placed by", def.name),
                rule.field(),
                def,
            );
        }
        if let Some(field) = contradicted_field(&def.field_placement, &def.field_placement) {
            panic!(
                "entity type '{}' is placed only where '{}' covers it and only where it does not",
                def.name,
                self.field_name(field).expect("checked above")
            );
        }
        for rule in def.warper.iter().flat_map(|warper| warper.within()) {
            assert!(
                known(rule.field()),
                "entity type '{}' warps in within an unregistered field",
                def.name
            );
        }
        if let Some(field) = def
            .warper
            .as_ref()
            .and_then(|warper| contradicted_field(warper.within(), warper.within()))
        {
            panic!(
                "entity type '{}' warps in only where '{}' covers it and only where it does not",
                def.name,
                self.field_name(field)
                    .expect("a warp rule reads a registered field")
            );
        }
        for act in &def.on_stand {
            match act {
                StandingAct::Field { field, area, .. } => {
                    assert!(
                        known(*field),
                        "entity type '{}' acts on an unregistered field when it stands",
                        def.name
                    );
                    require_area_stat_carried(def, *area, || {
                        format!(
                            "entity type '{}' reads the area of its act on standing from a stat it does not carry",
                            def.name
                        )
                    });
                }
            }
        }
        for field_effect in &def.field_effects {
            assert!(
                known(field_effect.field()),
                "entity type '{}' answers to an unregistered field",
                def.name
            );
            self.check_spreads_on(
                &format!("entity type '{}' answers to", def.name),
                field_effect.field(),
                def,
            );
            assert!(
                field_effect.effects().next().is_some(),
                "entity type '{}' has a field effect with nothing inside or outside",
                def.name
            );
            for effect in field_effect.effects() {
                match effect {
                    EntityEffect::Modifiers(modifiers) => {
                        assert!(
                            !modifiers.modifiers().is_empty(),
                            "entity type '{}' has a field effect with no modifiers",
                            def.name
                        );
                        self.check_pool_shift(
                            &format!("entity type '{}' field effect", def.name),
                            modifiers,
                        );
                        for modifier in modifiers.modifiers() {
                            assert!(
                                modifier.stat.index() < self.entity_stats.len(),
                                "entity type '{}' has a field effect on an unregistered entity stat",
                                def.name
                            );
                            // A modifier folds into a stat the instance carries;
                            // one on a stat the type never declares would validate
                            // and do nothing.
                            assert!(
                                def.base_stat(modifier.stat).is_some(),
                                "entity type '{}' has a field effect on stat '{}', which the type does not carry",
                                def.name,
                                self.entity_stats
                                    .iter()
                                    .find(|(_, id)| **id == modifier.stat)
                                    .map_or("?", |(name, _)| name.as_str())
                            );
                        }
                    }
                    EntityEffect::Disable | EntityEffect::Conceal => {}
                }
            }
            if let Some(requirement) = field_effect.holds_while() {
                let effects: Vec<EntityEffect> = field_effect.effects().cloned().collect();
                self.validate_held(
                    &format!("entity type '{}' field effect", def.name),
                    requirement,
                    &effects,
                );
            }
        }
    }

    /// Checks that a detection reveals registered layers only. A blind one
    /// names none.
    fn validate_detection(&self, owner: &str, detection: Detection) {
        match detection {
            Detection::Reveals(layers) => {
                let unregistered = layers & !self.registered_layers();
                assert!(
                    unregistered == LayerMask::EMPTY,
                    "{owner} detects on unregistered layers {unregistered}"
                );
            }
            Detection::Blind => {}
        }
    }

    /// Checks that every research the type can host was minted by this registry.
    fn validate_researcher(&self, def: &EntityTypeDef) {
        let Some(researcher) = &def.researcher else {
            return;
        };

        for research in researcher.researches() {
            assert!(
                research.index() < self.research_defs.len(),
                "entity type '{}' hosts an unregistered research",
                def.name
            );
        }
    }

    /// Checks every requirement entry — see [`Self::validate_requirement`].
    fn validate_requires(&self, owner: &str, requires: &[Requirement]) {
        for entry in requires {
            self.validate_requirement(owner, entry);
        }
    }

    /// Checks one requirement and everything under it: a node names at least
    /// one requirement, a name resolves to exactly one registered thing, a
    /// research was minted here, a stat is registered, a bound passes
    /// [`Self::validate_bound`] (a pool's [`Self::validate_pool_bound`]), and a
    /// stretch of ticks is at least one.
    fn validate_requirement(&self, owner: &str, requirement: &Requirement) {
        match requirement {
            Requirement::All(items) | Requirement::Any(items) => {
                assert!(
                    !items.is_empty(),
                    "{owner} requires a list of nothing; a requirement names at least one thing"
                );
                for item in items {
                    self.validate_requirement(owner, item);
                }
            }
            Requirement::Unless(item) => self.validate_requirement(owner, item),
            Requirement::EntityType(name) => {
                assert!(
                    self.defs_by_name.contains_key(name),
                    "{owner} requires the entity type '{name}', which is not registered"
                );
                assert!(
                    !self.tags.contains(name),
                    "{owner} requires the entity type '{name}', which is also a registered tag"
                );
            }
            Requirement::Tag(name) => {
                assert!(
                    self.tags.contains(name),
                    "{owner} requires the tag '{name}', which is not registered"
                );
                assert!(
                    !self.defs_by_name.contains_key(name),
                    "{owner} requires the tag '{name}', which is also a registered entity type"
                );
            }
            Requirement::Research(research) => assert!(
                research.index() < self.research_defs.len(),
                "{owner} requires a research this registry never minted"
            ),
            Requirement::Annexed(name) => {
                let annex = self.entity(name).is_some_and(|def| def.annex.is_some());
                assert!(
                    annex,
                    "{owner} requires '{name}' docked, which is not a registered annex"
                );
            }
            Requirement::Health(bound) => self.validate_pool_bound(owner, "health", *bound),
            Requirement::Energy(bound) => self.validate_pool_bound(owner, "energy", *bound),
            Requirement::Stat { stat, bound } => {
                assert!(
                    stat.index() < self.entity_stat_defs.len(),
                    "{owner} requires a stat this registry never registered"
                );
                self.validate_bound(
                    owner,
                    self.entity_stat_name(*stat)
                        .expect("the stat was checked registered above"),
                    *bound,
                );
            }
            Requirement::Risen | Requirement::Idle => {}
            Requirement::IdleFor(ticks) => assert!(
                *ticks > 0,
                "{owner} requires idling for no ticks at all; idle_for is at least one"
            ),
            Requirement::UnhurtFor(ticks) => assert!(
                *ticks > 0,
                "{owner} requires no hit for no ticks at all; unhurt_for is at least one"
            ),
            Requirement::Over {
                terrains, layers, ..
            } => {
                match terrains {
                    Terrains::Only(terrains) => assert!(
                        *terrains != TerrainMask::EMPTY,
                        "{owner} requires standing over no terrain at all; name one or \"any\""
                    ),
                    Terrains::Any => {}
                }
                self.validate_terrains(owner, *terrains);
                assert!(
                    *layers != LayerMask::EMPTY,
                    "{owner} requires standing on no layer at all; name the layers"
                );
                let unregistered = *layers & !self.registered_layers();
                assert!(
                    unregistered == LayerMask::EMPTY,
                    "{owner} requires standing on unregistered layers {unregistered}"
                );
            }
        }
    }

    /// Checks one bound on `what`: an amount and a share are each above none.
    fn validate_bound(&self, owner: &str, what: &str, bound: Bound) {
        match bound {
            Bound::Amount(Threshold::Under(amount)) => assert!(
                amount > FixedU64::ZERO,
                "{owner} requires {what} under nothing, which is never met"
            ),
            Bound::Amount(Threshold::AtLeast(amount)) => assert!(
                amount > FixedU64::ZERO,
                "{owner} requires {what} at least nothing, which always holds"
            ),
            Bound::Share(threshold) => assert!(
                threshold.number() > FixedU64::ZERO,
                "{owner} requires {what} at a share of none; a share is above 0"
            ),
        }
    }

    /// Checks one bound on the pool `what`, as [`Self::validate_bound`] does,
    /// and a share of its maximum at most the whole of it.
    fn validate_pool_bound(&self, owner: &str, what: &str, bound: Bound) {
        self.validate_bound(owner, what, bound);
        match bound {
            Bound::Share(threshold) => {
                let share = threshold.number();
                assert!(
                    share <= FixedU64::ONE,
                    "{owner} requires {what} at a share of {share} of its maximum; a pool holds at most 1"
                );
            }
            Bound::Amount(_) => {}
        }
    }

    /// Checks that every requirement can be met in some order of unlocking:
    /// a type or a research is unlockable once its requirement is met with
    /// what is unlockable already, from the ones that require nothing up;
    /// what never joins — two types requiring each other, a research
    /// requiring a type that requires the research — is refused, as is any
    /// skill, change of form or buff whose requirement names it. A leaf that
    /// reads an entity's state is taken as met.
    fn validate_requirements_attainable(&self) {
        let mut types: BTreeSet<&str> = BTreeSet::new();
        let mut researches = vec![false; self.research_defs.len()];
        loop {
            let mut grew = false;
            for def in &self.defs {
                if !types.contains(def.name.as_str())
                    && self.attainable_all(&def.requires, &types, &researches)
                {
                    types.insert(def.name.as_str());
                    grew = true;
                }
            }
            for (index, def) in self.research_defs.iter().enumerate() {
                if !researches[index] && self.attainable_all(&def.requires, &types, &researches) {
                    researches[index] = true;
                    grew = true;
                }
            }
            if !grew {
                break;
            }
        }
        let unlocked = |owner: &str, requires: &[Requirement]| {
            if let Some(words) = requires
                .iter()
                .find_map(|entry| self.unattainable_words(entry, &types, &researches))
            {
                panic!("{owner} requires {words}, which can never be unlocked");
            }
        };
        for def in &self.defs {
            let owner = format!("entity type '{}'", def.name);
            unlocked(&owner, &def.requires);
            for morph in &def.morphs {
                unlocked(
                    &format!("{owner} changing into '{}'", morph.into_type()),
                    morph.requires(),
                );
            }
        }
        for (name, &id) in &self.researches {
            unlocked(
                &format!("research '{name}'"),
                &self.research_defs[id.index()].requires,
            );
        }
        for (name, &id) in &self.skills {
            unlocked(
                &format!("skill '{name}'"),
                &self.skill_defs[id.index()].requires,
            );
        }
        for (name, &id) in &self.entity_buffs {
            if let Some(requirement) = self.entity_buff_defs[id.index()].lasts_while() {
                unlocked(
                    &format!("entity buff '{name}'"),
                    std::slice::from_ref(requirement),
                );
            }
        }
    }

    /// The first thing under `requirement` that cannot be met with exactly
    /// `types` unlocked and the `researches` marked completed, in words — or
    /// `None` when the requirement is attainable. An `any` with no live branch
    /// names every branch.
    fn unattainable_words(
        &self,
        requirement: &Requirement,
        types: &BTreeSet<&str>,
        researches: &[bool],
    ) -> Option<String> {
        if self.attainable(requirement, types, researches) {
            return None;
        }
        Some(match requirement {
            Requirement::All(items) => items
                .iter()
                .find_map(|item| self.unattainable_words(item, types, researches))
                .expect("an unmet all has an unmet branch"),
            Requirement::Any(items) => format!(
                "one of {}",
                items
                    .iter()
                    .map(|item| self
                        .unattainable_words(item, types, researches)
                        .expect("an unmet any has no met branch"))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Requirement::EntityType(name) => format!("the entity type '{name}'"),
            Requirement::Annexed(name) => format!("'{name}' docked"),
            Requirement::Tag(tag) => format!("a type carrying the tag '{tag}'"),
            Requirement::Research(research) => format!(
                "the research '{}'",
                self.research_name(*research)
                    .expect("a requirement's research was checked minted here")
            ),
            Requirement::Unless(_) => unreachable!("a negation is taken as attainable"),
            Requirement::Health(_)
            | Requirement::Energy(_)
            | Requirement::Stat { .. }
            | Requirement::Risen
            | Requirement::Idle
            | Requirement::IdleFor(_)
            | Requirement::UnhurtFor(_)
            | Requirement::Over { .. } => unreachable!("a state leaf is taken as met"),
        })
    }

    /// Whether every one of `requires` is attainable — see [`Self::attainable`].
    fn attainable_all(
        &self,
        requires: &[Requirement],
        types: &BTreeSet<&str>,
        researches: &[bool],
    ) -> bool {
        requires
            .iter()
            .all(|entry| self.attainable(entry, types, researches))
    }

    /// Whether `requirement` is met with exactly `types` unlocked and exactly
    /// the `researches` marked completed, a state leaf taken as met.
    fn attainable(
        &self,
        requirement: &Requirement,
        types: &BTreeSet<&str>,
        researches: &[bool],
    ) -> bool {
        match requirement {
            Requirement::All(items) => items
                .iter()
                .all(|item| self.attainable(item, types, researches)),
            Requirement::Any(items) => items
                .iter()
                .any(|item| self.attainable(item, types, researches)),
            // Met by the thing being absent, which content can always be.
            Requirement::Unless(_) => true,
            Requirement::EntityType(name) | Requirement::Annexed(name) => {
                types.contains(name.as_str())
            }
            Requirement::Tag(tag) => self
                .defs
                .iter()
                .any(|def| def.tags.contains(tag) && types.contains(def.name.as_str())),
            Requirement::Research(research) => researches[research.index()],
            Requirement::Health(_)
            | Requirement::Energy(_)
            | Requirement::Stat { .. }
            | Requirement::Risen
            | Requirement::Idle
            | Requirement::IdleFor(_)
            | Requirement::UnhurtFor(_)
            | Requirement::Over { .. } => true,
        }
    }

    /// Checks a buff that holds `While` a requirement — see
    /// [`Self::validate_held`].
    fn validate_while(&self, name: &str, buff: &EntityBuffDef) {
        let Some(requirement) = buff.lasts_while() else {
            return;
        };
        self.validate_held(&format!("entity buff '{name}'"), requirement, &buff.effects);
    }

    /// Checks something that holds while `requirement` is met: the
    /// requirement resolves like any other, and the modifiers of `effects`
    /// leave alone every stat it is judged on, and never move the maximum that
    /// caps a pool it reads an amount of by share or difference the way that
    /// fails the requirement: up where a higher amount fails it, down where a
    /// lower one does.
    fn validate_held(&self, owner: &str, requirement: &Requirement, effects: &[EntityEffect]) {
        self.validate_requirement(owner, requirement);
        let mut judged: Vec<(EntityStatId, Judged)> = Vec::new();
        judged_stats(requirement, Negation::Plain, &mut judged);
        for effect in effects {
            match effect {
                EntityEffect::Modifiers(modifiers) => {
                    for modifier in modifiers.modifiers() {
                        let stat = || {
                            self.entity_stat_name(modifier.stat)
                                .expect("an effect's modifiers name registered stats")
                        };
                        for (judged_stat, judgment) in &judged {
                            if *judged_stat != modifier.stat {
                                continue;
                            }
                            match judgment {
                                Judged::Read => panic!(
                                    "{owner} holds while it judges '{}', which its own modifiers move",
                                    stat()
                                ),
                                Judged::Capping(rising) => {
                                    let direction = match modifier.magnitude >= FixedI64::ZERO {
                                        true => Direction::Raising,
                                        false => Direction::Lowering,
                                    };
                                    match (modifiers, direction, rising) {
                                        (
                                            EntityModifiers::PoolMaximums {
                                                pool_shift: PoolShift::Share | PoolShift::Difference,
                                                ..
                                            },
                                            Direction::Raising,
                                            Rising::Fails,
                                        )
                                        | (
                                            EntityModifiers::PoolMaximums {
                                                pool_shift: PoolShift::Share | PoolShift::Difference,
                                                ..
                                            },
                                            Direction::Lowering,
                                            Rising::Holds,
                                        ) => panic!(
                                            "{owner} holds on an amount of a pool capped by '{}', which its own modifiers shift past its line",
                                            stat()
                                        ),
                                        (
                                            EntityModifiers::PoolMaximums {
                                                pool_shift: PoolShift::Share | PoolShift::Difference,
                                                ..
                                            },
                                            Direction::Raising,
                                            Rising::Holds,
                                        )
                                        | (
                                            EntityModifiers::PoolMaximums {
                                                pool_shift: PoolShift::Share | PoolShift::Difference,
                                                ..
                                            },
                                            Direction::Lowering,
                                            Rising::Fails,
                                        )
                                        | (
                                            EntityModifiers::PoolMaximums {
                                                pool_shift: PoolShift::Clamp,
                                                ..
                                            }
                                            | EntityModifiers::Stats(_),
                                            Direction::Raising | Direction::Lowering,
                                            Rising::Fails | Rising::Holds,
                                        ) => {}
                                    }
                                }
                            }
                        }
                    }
                }
                EntityEffect::Disable | EntityEffect::Conceal => {}
            }
        }
    }

    /// Checks that every `over` a type's own passives, skills, changes of
    /// form, field effects' `holds_while` and the buffs its own skills put on
    /// it must meet names ground the type can stand on: one of its domain's
    /// terrains on its domain's layer. A leaf under `any` or `unless` is not
    /// checked.
    fn validate_standing_asked(&self, def: &EntityTypeDef) {
        let passives = def.passives.iter().filter_map(|&passive| {
            let requirement = self.entity_buff_defs[passive.index()].lasts_while()?;
            Some((
                format!(
                    "passive '{}'",
                    self.entity_buff_name(passive)
                        .expect("a passive is checked registered before")
                ),
                std::slice::from_ref(requirement),
            ))
        });
        let skills = def.skills.iter().map(|&skill| {
            (
                format!(
                    "skill '{}'",
                    self.skill_name(skill)
                        .expect("a type's skill comes from this registry")
                ),
                &self
                    .skill_def(skill)
                    .expect("a type's skill comes from this registry")
                    .requires[..],
            )
        });
        let morphs = def.morphs.iter().map(|morph| {
            (
                format!("change into '{}'", morph.into_type()),
                morph.requires(),
            )
        });
        let field_effects = def.field_effects.iter().filter_map(|field_effect| {
            field_effect.holds_while().map(|requirement| {
                (
                    format!(
                        "effect of field '{}'",
                        self.field_name(field_effect.field())
                            .expect("a type's field effect names a registered field")
                    ),
                    std::slice::from_ref(requirement),
                )
            })
        });
        let self_buffs = def.skills.iter().filter_map(|&skill| {
            let buff = self
                .skill_def(skill)
                .expect("a type's skill comes from this registry")
                .entity_effect()?
                .buff_on_caster()?;
            let requirement = self.entity_buff_defs[buff.index()].lasts_while()?;
            Some((
                format!(
                    "buff '{}' its skill '{}' puts on it",
                    self.entity_buff_name(buff)
                        .expect("a skill's buff comes from this registry"),
                    self.skill_name(skill)
                        .expect("a type's skill comes from this registry")
                ),
                std::slice::from_ref(requirement),
            ))
        });
        let askers = passives
            .chain(skills)
            .chain(morphs)
            .chain(field_effects)
            .chain(self_buffs);
        for (asker, requires) in askers {
            let leaves = requires.iter().flat_map(Requirement::must_hold);
            for leaf in leaves {
                match leaf {
                    Requirement::Over {
                        terrains, layers, ..
                    } => {
                        let stands = def.location.is_some_and(|location| {
                            let domain = self.domain_def(location.domain());
                            terrains.mask(self) & self.domain_terrains(&location)
                                != TerrainMask::EMPTY
                                && *layers & domain.layer() != LayerMask::EMPTY
                        });
                        assert!(
                            stands,
                            "entity type '{}' never stands where its {asker} asks: over {} on layers {layers}",
                            def.name,
                            terrains.mask(self)
                        );
                    }
                    Requirement::All(_)
                    | Requirement::Any(_)
                    | Requirement::Unless(_)
                    | Requirement::EntityType(_)
                    | Requirement::Tag(_)
                    | Requirement::Research(_)
                    | Requirement::Annexed(_)
                    | Requirement::Health(_)
                    | Requirement::Energy(_)
                    | Requirement::Stat { .. }
                    | Requirement::Risen
                    | Requirement::Idle
                    | Requirement::IdleFor(_)
                    | Requirement::UnhurtFor(_) => {}
                }
            }
        }
    }

    /// Checks that a skill cast through an order never reads its caster's
    /// idleness, which its own order decides: not in its requirements, nor in
    /// the requirement the buff it puts on its caster is held `While`.
    fn validate_cast_requires(&self, name: &str, skill: &SkillDef) {
        match &skill.caster {
            SkillCaster::Entity {
                casting: Casting::Instant | Casting::Delayed { .. },
                effect,
                ..
            } => {
                assert!(
                    !skill.requires.iter().any(Requirement::reads_idleness),
                    "skill '{name}' asks whether its caster is idle, which its own cast order decides"
                );
                let lasts_while = effect
                    .buff_on_caster()
                    .and_then(|buff| self.entity_buff_defs[buff.index()].lasts_while());
                if let Some(requirement) = lasts_while {
                    assert!(
                        !requirement.reads_idleness(),
                        "skill '{name}' puts on its caster a buff held on its idleness, which its own cast order decides; a transient cast leaves it as it was"
                    );
                }
            }
            SkillCaster::Entity {
                casting: Casting::Transient,
                ..
            }
            | SkillCaster::Player { .. } => {}
        }
    }

    /// Checks that no change of form a type takes reads its idleness, which
    /// its own change decides.
    fn validate_change_requires(&self, def: &EntityTypeDef) {
        for morph in &def.morphs {
            assert!(
                !morph.requires().iter().any(Requirement::reads_idleness),
                "entity type '{}' asks whether it is idle to change into '{}', which its own change decides",
                def.name,
                morph.into_type()
            );
        }
    }

    /// Checks the buffs a type bears of itself: each registered here, none
    /// named twice, each held `While` a requirement, and every stat one
    /// modifies carried by the type.
    fn validate_passives(&self, def: &EntityTypeDef) {
        let mut seen: BTreeSet<EntityBuffId> = BTreeSet::new();
        for &passive in &def.passives {
            assert!(
                passive.index() < self.entity_buff_defs.len(),
                "entity type '{}' bears a passive this registry never registered",
                def.name
            );
            let name = self
                .entity_buff_name(passive)
                .expect("the passive was checked registered above");
            assert!(
                seen.insert(passive),
                "entity type '{}' bears passive '{name}' twice",
                def.name
            );
            let buff = &self.entity_buff_defs[passive.index()];
            match buff.lasts_while() {
                Some(_) => {}
                None => panic!(
                    "entity type '{}' bears passive '{name}', which does not hold on a requirement",
                    def.name
                ),
            }
            for effect in &buff.effects {
                match effect {
                    EntityEffect::Modifiers(modifiers) => {
                        for modifier in modifiers.modifiers() {
                            assert!(
                                def.base_stat(modifier.stat).is_some(),
                                "entity type '{}' bears passive '{name}', which modifies '{}' it does not carry",
                                def.name,
                                self.entity_stat_name(modifier.stat)
                                    .expect("a buff's modifiers name registered stats")
                            );
                        }
                    }
                    EntityEffect::Disable | EntityEffect::Conceal => {}
                }
            }
        }
    }

    /// Checks that the things a type holds on a requirement — its passives and
    /// its field effects — never feed each other around a loop: one moving
    /// what the next one's requirement judges, back to the first.
    fn validate_holder_loops(&self, def: &EntityTypeDef) {
        let mut holders: Vec<RequirementHolder> = Vec::new();
        for &passive in &def.passives {
            let buff = &self.entity_buff_defs[passive.index()];
            let requirement = buff
                .lasts_while()
                .expect("a passive holds on a requirement, as validate_passives checks");
            let mut judged = Vec::new();
            judged_stats(requirement, Negation::Plain, &mut judged);
            let name = self
                .entity_buff_name(passive)
                .expect("a passive is a registered buff");
            holders.push(RequirementHolder {
                name: format!("passive '{name}'"),
                judged,
                effects: buff.effects.clone(),
            });
        }
        for (index, field_effect) in def.field_effects.iter().enumerate() {
            if let Some(requirement) = field_effect.holds_while() {
                let mut judged = Vec::new();
                judged_stats(requirement, Negation::Plain, &mut judged);
                holders.push(RequirementHolder {
                    name: format!("field effect {}", index + 1),
                    judged,
                    effects: field_effect.effects().cloned().collect(),
                });
            }
        }
        let feeds = |from: usize, to: usize| {
            from != to
                && holders[from].effects.iter().any(|effect| match effect {
                    EntityEffect::Modifiers(modifiers) => {
                        modifiers.modifiers().iter().any(|modifier| {
                            holders[to].judged.iter().any(|(stat, judgment)| {
                                *stat == modifier.stat && moves_judged(modifiers, judgment)
                            })
                        })
                    }
                    EntityEffect::Disable | EntityEffect::Conceal => false,
                })
        };
        for start in 0..holders.len() {
            if let Some(path) = loop_through(start, holders.len(), &feeds) {
                let names: Vec<&str> = path
                    .iter()
                    .map(|&index| holders[index].name.as_str())
                    .collect();
                panic!(
                    "entity type '{}' holds {} on requirements that feed each other",
                    def.name,
                    names.join(" → ")
                );
            }
        }
    }

    /// Checks that every bonus a type names can ever be matched: a key stands for
    /// a registered entity type or a registered tag, since a hit is judged against
    /// its victim's type name and its tags and nothing else.
    ///
    /// A name meaning both is fine — the bonus applies once either way — which is
    /// why this is looser than [`validate_requires`](Self::validate_requires),
    /// where naming two things leaves the requirement genuinely unclear.
    ///
    /// Runs in [`validate`](Self::validate) rather than at registration, because a
    /// bonus may name a type registered after the attacker that fears it.
    fn validate_bonus_damage_vs(&self, def: &EntityTypeDef) {
        for name in def.bonus_damage_vs.keys() {
            assert!(
                self.defs_by_name.contains_key(name) || self.tags.contains(name),
                "entity type '{}' deals bonus damage to '{name}', which is not a \
                 registered entity type or tag, so the bonus could never apply",
                def.name
            );
        }
    }

    /// Checks the engine's built-in stats: a declared speed, repair speed,
    /// supply, cargo capacity or lifetime is positive (a zero would be
    /// meaningless); a stat the engine reads as a whole number is at
    /// least its floor; an attacker — one carrying the [`EntityStatId::DAMAGE`] stat —
    /// also carries the rest of its weapon; and the hit lands within the attack
    /// cycle (`damage_point <= attack_period`).
    /// Content's own custom stats are engine-transparent and not checked here.
    fn validate_stats(&self, def: &EntityTypeDef) {
        // Declaring any of these at zero says nothing an omitted stat would not
        // — or, for a capacity, declares a capability that can never act.
        for stat in [
            EntityStatId::SPEED,
            EntityStatId::REPAIR_SPEED,
            EntityStatId::SUPPLY_PROVIDED,
            EntityStatId::SUPPLY_COST,
            EntityStatId::CARGO_CAPACITY,
            EntityStatId::LIFETIME,
        ] {
            if let Some(value) = def.base_stat(stat) {
                assert!(
                    value > FixedU64::ZERO,
                    "entity type '{}' has a non-positive {} stat",
                    def.name,
                    ENTITY_BUILTIN_STATS[stat.index()].name,
                );
            }
        }

        // A floored stat is one the engine reads as a whole number — ticks rounded
        // up, cells and counts truncated — so an authored value below the floor
        // is a number the type never actually has: the fold raises it to the
        // floor on the first tick. Driven off the registered
        // floors, content's own stats included, so a declaration and the fold
        // cannot disagree.
        for (name, &stat) in &self.entity_stats {
            let floor = self.entity_stat_defs[stat.index()].floor();
            if floor == FixedU64::ZERO {
                continue;
            }
            if let Some(value) = def.base_stat(stat) {
                assert!(
                    value >= floor,
                    "entity type '{}' has {name} below its minimum of {floor}",
                    def.name,
                );
            }
        }

        // A limit nothing reads is a limit its author believes in. Each of these is
        // read by exactly one rule, so declaring it without the thing that rule
        // governs is an author expecting behaviour that can never happen — a gun
        // they think slews, a body they think lines up first.
        let bears_on_its_own = !def.turrets.is_empty();
        for (stat, governs, missing) in [
            (EntityStatId::DAMAGE, def.can_attack(), "has no weapon"),
            (EntityStatId::SPEED, def.can_move(), "cannot move"),
            (EntityStatId::WEIGHT, def.can_move(), "cannot move"),
            (EntityStatId::TURN_RATE, def.can_move(), "cannot move"),
            (EntityStatId::PIVOT_ANGLE, def.can_move(), "cannot move"),
            (EntityStatId::ATTACK_ARC, def.can_attack(), "has no weapon"),
            (
                EntityStatId::AIM_RATE,
                bears_on_its_own,
                "carries no turret",
            ),
        ] {
            assert!(
                governs || def.base_stat(stat).is_none(),
                "entity type '{}' declares {} but {missing}",
                def.name,
                ENTITY_BUILTIN_STATS[stat.index()].name,
            );
        }

        // A gun sits on the body that carries it, so it has to fit on it — and the
        // stats it reads have to be there to read.
        assert!(
            def.turrets.is_empty() || def.location.is_some(),
            "entity type '{}' mounts turrets but has no footprint to mount them on",
            def.name,
        );
        for mount in &def.turrets {
            let turret = self.turret_def(mount.turret());
            let location = def
                .location
                .expect("a type mounting turrets has a footprint");
            let fits_in = |footprint: CellSize| {
                mount.origin().x + mount.size().width <= footprint.width
                    && mount.origin().y + mount.size().height <= footprint.height
            };
            let fits = fits_in(location.size()) && fits_in(location.span());
            assert!(
                fits,
                "entity type '{}' mounts a turret outside its own footprint",
                def.name,
            );
            // A turret that shoots while the body goes about its orders needs a
            // body that goes somewhere: on anything else the conduct is a
            // behaviour its author expects and nothing can honour.
            if matches!(turret.conduct(), WeaponConduct::OnTheMove) {
                assert!(
                    def.can_move(),
                    "entity type '{}' carries a turret that fires on the move but cannot move",
                    def.name,
                );
            }
            for (stat, what) in [
                (turret.stats().damage, "damage"),
                (turret.stats().range, "range"),
                (turret.stats().acquire_range, "acquisition range"),
                (turret.stats().period, "cycle"),
                (turret.stats().damage_point, "damage point"),
            ] {
                assert!(
                    def.base_stat(stat).is_some(),
                    "entity type '{}' carries a turret whose {what} reads {}, which it does not declare",
                    def.name,
                    self.entity_stat_name(stat)
                        .unwrap_or("a stat it never named"),
                );
            }
        }

        if def.can_move() {
            // The speed and both turning rates are read every tick a body
            // walks — the rates one while it is moving, one while it is
            // standing — and omitting any would leave the movement rules to
            // guess at what the body can do. The weight is what the body is
            // pushed by among bodies of its rank and precedence.
            for stat in [
                EntityStatId::SPEED,
                EntityStatId::TURN_RATE,
                EntityStatId::PIVOT_RATE,
                EntityStatId::WEIGHT,
            ] {
                assert!(
                    def.base_stat(stat).is_some(),
                    "entity type '{}' moves but is missing {}",
                    def.name,
                    ENTITY_BUILTIN_STATS[stat.index()].name,
                );
            }
        }

        // A body's own weapon fights by the standard numbers, so a type that
        // points one declares them all. What a turret reads is checked against
        // the stats that turret names, beside the mount that carries it.
        //
        // What a weapon reaches is required and never defaulted, which the type
        // system now says for us: a weapon cannot be stated without its targets.
        if def.attack.is_some() {
            for stat in [
                EntityStatId::DAMAGE,
                EntityStatId::ATTACK_RANGE,
                EntityStatId::ACQUIRE_RANGE,
                EntityStatId::ATTACK_PERIOD,
                EntityStatId::DAMAGE_POINT,
            ] {
                assert!(
                    def.base_stat(stat).is_some(),
                    "entity type '{}' points a weapon but is missing {}",
                    def.name,
                    ENTITY_BUILTIN_STATS[stat.index()].name,
                );
            }
        }

        if let (Some(period), Some(damage_point)) = (
            def.base_stat(EntityStatId::ATTACK_PERIOD),
            def.base_stat(EntityStatId::DAMAGE_POINT),
        ) {
            assert!(
                damage_point <= period,
                "entity type '{}' has a damage_point beyond its attack_period",
                def.name
            );
        }
    }

    /// Checks that a build capability carries the reach the order reads, and that the
    /// stat is not declared by something that cannot build.
    fn validate_build(&self, def: &EntityTypeDef) {
        if def.base_stat(EntityStatId::BUILD_RANGE).is_some() {
            assert!(
                def.builder.is_some(),
                "entity type '{}' declares build_range but cannot build",
                def.name
            );
        }
        if def.builder.is_some() {
            assert!(
                def.base_stat(EntityStatId::BUILD_RANGE).is_some(),
                "entity type '{}' can build but is missing build_range",
                def.name
            );
        }
    }

    /// Checks that a transporter is not itself transportable and lets some
    /// relation board.
    fn validate_transport(&self, def: &EntityTypeDef) {
        let Some(transporter) = def.transporter() else {
            return;
        };
        assert!(
            !transporter.boarding().is_empty(),
            "entity type '{}' lets no relation board",
            def.name
        );
        // A transporter riding inside another would nest holders; keeping the
        // two capabilities apart makes that unrepresentable.
        assert!(
            def.base_stat(EntityStatId::CARGO_SIZE).is_none(),
            "entity type '{}' lets bodies in and so cannot declare cargo_size",
            def.name
        );
    }

    /// Checks that what a gateway joins was minted by this registry.
    fn validate_gateway(&self, def: &EntityTypeDef) {
        let Some(gateway) = def.gateway() else {
            return;
        };
        let (what, minted) = match gateway.joins() {
            Joins::Network(network) => ("network", network.index() < self.network_defs.len()),
            Joins::Tunnel(tunnel) => ("tunnel", tunnel.index() < self.tunnel_defs.len()),
        };
        assert!(
            minted,
            "entity type '{}' joins an unregistered {what}",
            def.name
        );
    }

    /// Checks that a type declares every transport stat what it does reads,
    /// and none it leaves unread: a transporter reads all five; a gateway the
    /// boarding pair through doors bodies enter by, and through doors bodies
    /// leave by the unload range, with the unload period when what it joins
    /// holds.
    fn validate_transport_stats(&self, def: &EntityTypeDef) {
        let (capacity, entering, leaving, paced) = match &def.holder {
            Some(Holder::Transporter(_)) => (true, true, true, true),
            Some(Holder::Gateway(gateway)) => {
                let exits = gateway.doors().admits_exit();
                (
                    false,
                    gateway.doors().admits_entrance(),
                    exits,
                    exits && self.joins_hold(gateway.joins()),
                )
            }
            None => (false, false, false, false),
        };
        for (stat, read) in [
            (EntityStatId::CARGO_CAPACITY, capacity),
            (EntityStatId::LOAD_RANGE, entering),
            (EntityStatId::LOAD_PERIOD, entering),
            (EntityStatId::UNLOAD_RANGE, leaving),
            (EntityStatId::UNLOAD_PERIOD, paced),
        ] {
            let name = ENTITY_BUILTIN_STATS[stat.index()].name;
            match (read, def.base_stat(stat).is_some()) {
                (true, true) | (false, false) => {}
                (true, false) => panic!("entity type '{}' is missing {name}", def.name),
                (false, true) => panic!(
                    "entity type '{}' declares {name}, which nothing it does reads",
                    def.name
                ),
            }
        }
    }

    /// Checks that a carrying capability carries the reach the order reads, and that
    /// the stat is not declared by something that cannot carry.
    fn validate_harvest(&self, def: &EntityTypeDef) {
        if def.base_stat(EntityStatId::HARVEST_RANGE).is_some() {
            assert!(
                def.resource_carrier.is_some(),
                "entity type '{}' declares harvest_range but cannot carry resources",
                def.name
            );
        }
        if def.resource_carrier.is_some() {
            assert!(
                def.base_stat(EntityStatId::HARVEST_RANGE).is_some(),
                "entity type '{}' can carry resources but is missing harvest_range",
                def.name
            );
        }
    }

    /// Checks that a repair capability is complete and that the terms it
    /// charges by resolve. What it mends is settled once every type is
    /// registered, in [`validate_repairs`](Self::validate_repairs).
    fn validate_repair(&self, def: &EntityTypeDef) {
        // Both repair stats are read only through a repair capability, so either one
        // alone is content that can never take effect.
        for stat in [
            EntityStatId::REPAIR_SPEED,
            EntityStatId::REPAIR_COST_FACTOR,
            EntityStatId::REPAIR_RANGE,
        ] {
            if def.base_stat(stat).is_some() {
                assert!(
                    def.can_repair(),
                    "entity type '{}' declares {} but cannot repair",
                    def.name,
                    ENTITY_BUILTIN_STATS[stat.index()].name,
                );
            }
        }

        if let Some(ratio) = def.repair_ratio {
            assert!(
                ratio > FixedU64::ZERO,
                "entity type '{}' has a non-positive repair_ratio",
                def.name
            );
            assert!(
                def.production_time().is_some(),
                "entity type '{}' has a repair_ratio but no build or train_time \
                 to scale it against",
                def.name
            );
        }

        let Some(repairer) = def.repairer.as_ref() else {
            return;
        };

        for stat in [EntityStatId::REPAIR_SPEED, EntityStatId::REPAIR_RANGE] {
            assert!(
                def.base_stat(stat).is_some(),
                "entity type '{}' can repair but is missing {}",
                def.name,
                ENTITY_BUILTIN_STATS[stat.index()].name,
            );
        }
        match repairer.cost() {
            RepairCost::Free => {}
            // The factor is what turns a target's price into a repair bill, and it is
            // a stat so that an upgrade can move it.
            RepairCost::ProRata => assert!(
                def.base_stat(EntityStatId::REPAIR_COST_FACTOR).is_some(),
                "entity type '{}' charges pro-rata repair but is missing \
                 repair_cost_factor",
                def.name
            ),
            RepairCost::PerTick(price) => {
                for kind in price.keys() {
                    assert!(
                        self.has_resource(kind),
                        "entity type '{}' charges unregistered resource kind '{kind}' \
                         for repair",
                        def.name
                    );
                }
            }
            // Spending from a pool the type does not have would make the work free.
            RepairCost::Energy(_) => assert!(
                def.has_pool(PoolId::ENERGY),
                "entity type '{}' pays for repair with energy but has no energy pool",
                def.name
            ),
        }
    }

    /// Checks that the definition's race, if any, is registered.
    fn validate_race(&self, def: &EntityTypeDef) {
        if let Some(race) = &def.race {
            assert!(
                self.has_race(race),
                "entity type '{}' belongs to unregistered race '{race}'",
                def.name
            );
        }
    }

    /// Checks that every resource kind the definition references is registered.
    fn validate_resource_kinds(&self, def: &EntityTypeDef) {
        let check_kind = |kind: &str, role: &str| {
            assert!(
                self.has_resource(kind),
                "entity type '{}' references unregistered resource kind '{kind}' in its {role}",
                def.name
            );
        };

        for kind in def.price.keys() {
            check_kind(kind, "price");
        }
        if let Some(source) = &def.resource_source {
            check_kind(source.kind(), "resource source");
        }
        if let Some(carrier) = &def.resource_carrier {
            for kind in carrier.kinds() {
                check_kind(kind, "resource carrier");
            }
        }
        if let Some(storage) = &def.resource_storage {
            for kind in storage.kinds() {
                check_kind(kind, "resource storage");
            }
        }
    }

    /// Checks that every tag the definition carries is registered.
    fn validate_tags(&self, def: &EntityTypeDef) {
        for tag in &def.tags {
            assert!(
                self.has_tag(tag),
                "entity type '{}' references unregistered tag '{tag}'",
                def.name
            );
        }
    }

    /// Checks that the definition is in a domain this registry minted and
    /// occupies only registered layers, its domain's layer among them.
    fn validate_layers(&self, def: &EntityTypeDef) {
        let Some(location) = &def.location else {
            return;
        };

        assert!(
            location.domain().index() < self.domain_defs.len(),
            "entity type '{}' is in a domain this registry never minted",
            def.name
        );
        let layers = location.occupies();
        let unregistered = layers & !self.registered_layers();
        assert!(
            unregistered == LayerMask::EMPTY,
            "entity type '{}' occupies unregistered layers {unregistered}",
            def.name
        );
        let own = self.domain_def(location.domain()).layer();
        assert!(
            layers & own != LayerMask::EMPTY,
            "entity type '{}' occupies layers {layers} without layer {own}, its domain's",
            def.name
        );
    }

    /// Checks that every terrain `terrains` names is registered.
    fn validate_terrains(&self, owner: &str, terrains: Terrains) {
        match terrains {
            Terrains::Any => {}
            Terrains::Only(terrains) => {
                let registered = self.registered_terrains();
                assert!(
                    terrains & registered == terrains,
                    "{owner} names unregistered terrains {terrains}"
                );
            }
        }
    }

    /// Checks that every type in the definition's train catalogue is a
    /// registered trainable type.
    fn validate_trains(&self, def: &EntityTypeDef) {
        let Some(trainer) = &def.trainer else { return };

        for type_name in trainer.trains() {
            let trainable = self
                .entity(type_name)
                .is_some_and(|trained| trained.train_time.is_some());
            assert!(
                trainable,
                "entity type '{}' trains '{type_name}', which is not a registered trainable type",
                def.name
            );
        }
    }

    /// Checks that every type in the definition's warp-in catalogue is a
    /// registered type with a train time to cool down for and a rise, no annex,
    /// whose own field placement neither forbids a field the warper requires
    /// nor requires one the warper forbids — see [`contradicted_field`].
    fn validate_warps(&self, def: &EntityTypeDef) {
        let Some(warper) = &def.warper else { return };

        for type_name in warper.warps() {
            let warped = self.entity(type_name);
            assert!(
                warped.is_some_and(|warped| warped.train_time.is_some()),
                "entity type '{}' warps in '{type_name}', which is not a registered type with a train time",
                def.name
            );
            assert!(
                warped.is_some_and(|warped| warped.rise.is_some()),
                "entity type '{}' warps in '{type_name}', which declares no rise",
                def.name
            );
            let warped = warped.expect("checked above");
            assert!(
                warped.annex.is_none(),
                "entity type '{}' warps in '{type_name}', which is an annex",
                def.name
            );
            for rule in warper.within() {
                self.check_spreads_on(
                    &format!("entity type '{}' warps in '{type_name}' within", def.name),
                    rule.field(),
                    warped,
                );
            }
            let name = |field| {
                self.field_name(field)
                    .expect("a placement rule reads a registered field")
            };
            if let Some(field) = contradicted_field(warper.within(), &warped.field_placement) {
                panic!(
                    "entity type '{}' warps in '{type_name}' only where '{}' covers it, but '{type_name}' may not be placed on it",
                    def.name,
                    name(field)
                );
            }
            if let Some(field) = contradicted_field(&warped.field_placement, warper.within()) {
                panic!(
                    "entity type '{}' warps in '{type_name}' only where '{}' does not cover it, but '{type_name}' may be placed only on it",
                    def.name,
                    name(field)
                );
            }
        }
    }

    /// Checks that every type a death hands on is registered and stands
    /// somewhere, and that what remains rot into bottoms out.
    ///
    /// Runs in [`validate`](Self::validate) rather than at registration,
    /// because a type may be registered before what it leaves.
    fn validate_leaves(&self, def: &EntityTypeDef) {
        let Some(dying) = &def.dying else { return };

        for bequest in dying.leaves() {
            let left = bequest.entity_type();
            assert!(
                self.entity(left).is_some(),
                "entity type '{}' leaves '{left}', which is not registered",
                def.name
            );
        }

        // Remains rotting into remains are a decay chain, and a chain that
        // comes back round is a body that never leaves the map.
        if !def.is_remains() {
            return;
        }
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        let mut pending: Vec<&EntityTypeDef> = self.rots_into(def).collect();
        while let Some(next) = pending.pop() {
            assert!(
                next.name != def.name,
                "entity type '{}' rots into a chain that comes back round to '{}'",
                def.name,
                def.name
            );
            if seen.insert(next.name.as_str()) {
                pending.extend(self.rots_into(next));
            }
        }
    }

    /// What one remains type rots into: every remains among what its own death
    /// leaves.
    fn rots_into<'a>(&'a self, def: &'a EntityTypeDef) -> impl Iterator<Item = &'a EntityTypeDef> {
        def.dying
            .iter()
            .flat_map(|dying| dying.leaves())
            .filter_map(|bequest| self.entity(bequest.entity_type()))
            .filter(|left| left.is_remains())
    }

    /// Checks that a type tagged as remains defines only what remains can use:
    /// identity, footprint, tags, how it is picked out, the lifetime it lies
    /// there for, and a dying phase of its own for what it rots into.
    ///
    /// Implemented as an equality check against a minimal definition carrying
    /// only the allowed data, so fields added to [`EntityTypeDef`] later are
    /// refused until somebody decides what remains do with them.
    fn validate_remains(&self, def: &EntityTypeDef) {
        if !def.is_remains() {
            return;
        }

        assert!(
            def.base_stat(EntityStatId::LIFETIME).is_some(),
            "entity type '{}' is remains but carries no lifetime, so it would lie there for good",
            def.name
        );
        assert!(
            def.dying
                .as_ref()
                .is_none_or(|dying| dying.dying_time().is_none()),
            "entity type '{}' is remains and states a dying time: a body has lain its whole life already, so it goes the tick its decay ends",
            def.name
        );

        let mut allowed = EntityTypeDef::new(def.name.clone());
        allowed.race = def.race.clone();
        allowed.location = def.location;
        allowed.dying = def.dying.clone();
        allowed.tags = def.tags.clone();
        allowed.selection = def.selection.clone();
        allowed = allowed.with_stat(
            EntityStatId::LIFETIME,
            def.base_stat(EntityStatId::LIFETIME)
                .expect("the lifetime was just required"),
        );

        assert_eq!(
            *def, allowed,
            "entity type '{}' is remains, but defines live-gameplay data that remains never use",
            def.name
        );
    }

    /// Checks that every type and tag a cast's aim names is registered.
    ///
    /// Runs in [`validate`](Self::validate) rather than at registration,
    /// because a skill is registered before the type that carries it, and may
    /// well name that type.
    fn validate_aim(&self, name: &str, def: &SkillDef) {
        let SkillCaster::Entity { effect, .. } = &def.caster else {
            return;
        };
        match effect.target() {
            EntityCastTarget::Standing {
                whom: Whom { kinds, .. },
                ..
            }
            | EntityCastTarget::Fallen { kinds, .. } => {
                self.validate_kinds(&format!("skill '{name}'"), "aims at", kinds);
            }
            EntityCastTarget::Caster | EntityCastTarget::Ground { .. } => {}
        }
    }

    /// Checks that every type and tag a relocation names is registered: what
    /// its gathering takes, and what counts as a home.
    ///
    /// Runs in [`validate`](Self::validate).
    fn validate_journey(&self, name: &str, def: &SkillDef) {
        let SkillCaster::Entity {
            effect: EntityCastEffect::Relocate { journey, .. },
            ..
        } = &def.caster
        else {
            return;
        };
        let owner = format!("skill '{name}' relocation");
        match journey.as_ref() {
            Journey::FromCaster {
                to: FromCasterTo::Home(kinds),
                ..
            }
            | Journey::FromAim {
                to: FromAimTo::Home(kinds),
                ..
            } => self.validate_kinds(&owner, "goes home to", kinds),
            Journey::FromCaster {
                to: FromCasterTo::Aim(_),
                ..
            }
            | Journey::FromAim {
                to: FromAimTo::Caster,
                ..
            }
            | Journey::Swap { .. } => {}
        }
        if let Some(gathering) = journey.gathering() {
            self.validate_kinds(&owner, "gathers", &gathering.kinds);
        }
    }

    /// Checks that every type and tag a repairer names is registered.
    ///
    /// Runs in [`validate`](Self::validate) rather than at registration,
    /// because a type may mend one registered after it — or itself.
    fn validate_repairs(&self, def: &EntityTypeDef) {
        let Some(repairer) = &def.repairer else {
            return;
        };

        self.validate_kinds(
            &format!("entity type '{}'", def.name),
            "repairs",
            repairer.repairs(),
        );
    }

    /// Checks that every admission-list entry resolves to a registered entity
    /// type or tag. Carried types may register after their carrier, so this
    /// runs in the deferred pass.
    fn validate_carries(&self, def: &EntityTypeDef) {
        let Some(transporter) = def.transporter() else {
            return;
        };
        self.validate_kinds(
            &format!("entity type '{}'", def.name),
            "carries",
            transporter.carries(),
        );
    }

    /// Checks what gateways join: that every name its admission lists is
    /// registered, that it lets in no gateway that can be carried, that a
    /// network with gateways lets bodies out through one of them, and that a
    /// tunnel with ends can be bound and crossed: one of its end types builds,
    /// summons or trains one of them, and every such raiser and raised end let
    /// bodies across one way at least.
    fn validate_joins(&self) {
        for (name, &id) in &self.networks {
            let carries = self.network_defs[id.index()].carries();
            self.validate_kinds(&format!("network '{name}'"), "carries", carries);
            self.validate_no_gateway_carried(&format!("network '{name}'"), carries);
            let doors: Vec<Doors> = self
                .defs
                .iter()
                .filter_map(|def| {
                    let gateway = def.gateway()?;
                    match gateway.joins() {
                        Joins::Network(network) if network == id => Some(gateway.doors()),
                        Joins::Network(_) | Joins::Tunnel(_) => None,
                    }
                })
                .collect();
            assert!(
                doors.is_empty() || doors.iter().any(|doors| doors.admits_exit()),
                "network '{name}' has gateways, but none lets bodies out"
            );
        }
        for (name, &id) in &self.tunnels {
            let carries = self.tunnel_defs[id.index()].carries();
            self.validate_kinds(&format!("tunnel '{name}'"), "carries", carries);
            self.validate_no_gateway_carried(&format!("tunnel '{name}'"), carries);
            let ends: Vec<(&EntityTypeDef, Doors)> = self
                .defs
                .iter()
                .filter_map(|def| {
                    let gateway = def.gateway()?;
                    match gateway.joins() {
                        Joins::Tunnel(tunnel) if tunnel == id => Some((def, gateway.doors())),
                        Joins::Tunnel(_) | Joins::Network(_) => None,
                    }
                })
                .collect();
            if ends.is_empty() {
                continue;
            }
            let mut bound = false;
            for &(raiser, raiser_doors) in &ends {
                for &(raised, raised_doors) in &ends {
                    if !self.raises(raiser, &raised.name) {
                        continue;
                    }
                    bound = true;
                    assert!(
                        (raiser_doors.admits_entrance() && raised_doors.admits_exit())
                            || (raised_doors.admits_entrance() && raiser_doors.admits_exit()),
                        "tunnel '{name}': '{}' raises '{}', but neither end lets bodies in where the other lets them out",
                        raiser.name,
                        raised.name
                    );
                }
            }
            assert!(
                bound,
                "tunnel '{name}' has ends, but none builds, summons, trains or warps in another"
            );
        }
    }

    /// Checks that `carries` admits no gateway that can be carried.
    fn validate_no_gateway_carried(&self, what: &str, carries: &Kinds) {
        for def in &self.defs {
            if def.gateway().is_some() && def.base_stat(EntityStatId::CARGO_SIZE).is_some() {
                assert!(
                    !carries.admits(def),
                    "{what} lets in the gateway '{}'",
                    def.name
                );
            }
        }
    }

    /// Whether `def` builds, summons (by a skill of its own), trains or warps
    /// in the type named `other`.
    fn raises(&self, def: &EntityTypeDef, other: &str) -> bool {
        let builds = def
            .builder
            .as_ref()
            .is_some_and(|builder| builder.can_build(other));
        let trains = def
            .trainer
            .as_ref()
            .is_some_and(|trainer| trainer.can_train(other));
        let warps = def
            .warper
            .as_ref()
            .is_some_and(|warper| warper.can_warp(other));
        let summons = def
            .skills
            .iter()
            .filter_map(|&skill| self.skill_def(skill))
            .any(|skill| {
                matches!(
                    &skill.caster,
                    SkillCaster::Entity {
                        effect: EntityCastEffect::Summon { entity_type, .. },
                        ..
                    } if self.def(*entity_type).name == other
                )
            });
        builds || trains || warps || summons
    }

    /// Every registered type a filter names — one it lists, or one wearing a
    /// tag it lists.
    fn matching<'a>(&'a self, kinds: &'a Kinds) -> impl Iterator<Item = &'a EntityTypeDef> {
        self.defs.iter().filter(move |def| kinds.admits(def))
    }

    /// Every registered type one entry of a filter names.
    fn matching_one<'a>(&'a self, kind: &'a Kind) -> impl Iterator<Item = &'a EntityTypeDef> {
        self.defs.iter().filter(move |def| kind.names(def))
    }

    /// Checks that every name a filter lists is something this registry knows:
    /// a registered entity type, or a registered tag.
    ///
    /// Runs in [`validate`](Self::validate) rather than at registration,
    /// because a filter may name a type registered after the one that declares
    /// it.
    fn validate_kinds(&self, owner: &str, what: &str, kinds: &Kinds) {
        // The constructor refuses a filter that names nobody; one written past
        // it would quietly admit nothing at all.
        if let Kinds::Only(named) = kinds {
            assert!(!named.is_empty(), "{owner} {what} nothing at all");
        }
        for kind in kinds.kinds() {
            let known = match kind {
                Kind::Type(name) => self.defs_by_name.contains_key(name),
                Kind::Tag(tag) => self.tags.contains(tag),
            };
            assert!(
                known,
                "{owner} {what} {}, which is not registered",
                kind.describe()
            );
        }
    }

    /// Checks that a type working on itself — mending itself, or harvesting a
    /// kind it is a source of — does so in the open: nothing goes inside or
    /// sits on itself.
    fn validate_self_work(&self, def: &EntityTypeDef) {
        if let Some(repairer) = &def.repairer {
            let in_the_open = match repairer.presence() {
                WorkPresence::Present { .. } => true,
                WorkPresence::Hidden { .. } | WorkPresence::Attached(_) => false,
            };
            assert!(
                !repairer.self_repair() || in_the_open,
                "entity type '{}' repairs itself and so mends in the open",
                def.name
            );
        }
        if let (Some(carrier), Some(source)) = (&def.resource_carrier, &def.resource_source)
            && let Some(data) = carrier.harvest_data(source.kind())
        {
            let in_the_open = match data.presence() {
                WorkPresence::Present { .. } => true,
                WorkPresence::Hidden { .. } | WorkPresence::Attached(_) => false,
            };
            assert!(
                in_the_open,
                "entity type '{}' harvests '{}' it is a source of and so works it in the open",
                def.name,
                source.kind()
            );
        }
    }

    /// Checks that no presence the definition declares admits nobody.
    fn validate_crews(&self, def: &EntityTypeDef) {
        let mut presences: Vec<&WorkPresence> = Vec::new();
        if let Some(builder) = &def.builder
            && let BuilderAttendance::Crew(presence) = builder.attendance()
        {
            presences.push(presence);
        }
        if let Some(repairer) = &def.repairer {
            presences.push(repairer.presence());
        }
        if let Some(carrier) = &def.resource_carrier {
            for kind in carrier.kinds() {
                presences.push(
                    carrier
                        .harvest_data(kind)
                        .expect("a carrier's kinds are the keys of its catalogue")
                        .presence(),
                );
            }
        }
        for presence in presences {
            let admits_nobody = match presence.crewing() {
                Crewing::Counted(at_once) => at_once.admits_nobody(),
                Crewing::Seated => false,
            };
            assert!(
                !admits_nobody,
                "entity type '{}' declares a crew limit of nobody",
                def.name
            );
        }
    }

    /// Checks that every attachment a type's capabilities declare names a
    /// berth group the jobs it reaches offer: every type a builder raises, at
    /// least one source of a kind a carrier attaches for, and at least one type
    /// a repairer mends; and that every job offering the group stands on the
    /// worker's layer.
    ///
    /// Runs in [`validate`](Self::validate) rather than at registration, because
    /// a worker may be registered before the jobs it attaches to.
    fn validate_berths(&self, def: &EntityTypeDef) {
        let offers = |job: &EntityTypeDef, group: &str| {
            job.berths
                .as_ref()
                .is_some_and(|berths| berths.group(group).is_some())
        };

        if let Some(builder) = &def.builder
            && let BuilderAttendance::Crew(WorkPresence::Attached(attachment)) =
                builder.attendance()
        {
            for type_name in builder.builds() {
                assert!(
                    self.entity(type_name)
                        .is_some_and(|built| offers(built, attachment.berths())),
                    "entity type '{}' attaches to berth group '{}' of '{type_name}', which declares no such group",
                    def.name,
                    attachment.berths()
                );
                self.check_seated_layer(
                    &format!("entity type '{}' building", def.name),
                    self.entity(type_name).expect("checked above"),
                    def,
                );
            }
        }
        if let Some(carrier) = &def.resource_carrier {
            for kind in carrier.kinds() {
                let data = carrier
                    .harvest_data(kind)
                    .expect("a carrier's kinds are the keys of its catalogue");
                if let WorkPresence::Attached(attachment) = data.presence() {
                    // Only the sources the carrier's kind admits count: a group
                    // offered by a seam it may not work is a group it can never
                    // sit in.
                    let offering = || {
                        self.entities().filter(|source| {
                            source
                                .resource_source
                                .as_ref()
                                .is_some_and(|resource| resource.kind() == kind)
                                && data.sources().admits(source)
                                && offers(source, attachment.berths())
                        })
                    };
                    let offered = offering().next().is_some();
                    assert!(
                        offered,
                        "entity type '{}' attaches to berth group '{}' of {kind} sources, and no {kind} source it may work declares such a group",
                        def.name,
                        attachment.berths()
                    );
                    for source in offering() {
                        self.check_seated_layer(
                            &format!("entity type '{}' harvesting", def.name),
                            source,
                            def,
                        );
                    }
                }
            }
        }
        if let Some(repairer) = &def.repairer
            && let WorkPresence::Attached(attachment) = repairer.presence()
        {
            let offering = || {
                self.entities().filter(|target| {
                    repairer.repairs().admits(target) && offers(target, attachment.berths())
                })
            };
            assert!(
                offering().next().is_some(),
                "entity type '{}' attaches to berth group '{}' of what it mends, and no registered type it mends declares such a group",
                def.name,
                attachment.berths()
            );
            for target in offering() {
                self.check_seated_layer(
                    &format!("entity type '{}' mending", def.name),
                    target,
                    def,
                );
            }
        }
    }

    /// Checks what a breeder declares: the type it breeds is registered, stands
    /// somewhere, is not the breeder itself and is a broodling that sits in a
    /// group the breeder offers, with at least the limit in slots, is one cell
    /// across and stands on the layer of the breeder and of every form it
    /// changes into or through that seats it; a period read from a stat names
    /// one the breeder carries.
    ///
    /// Runs in [`validate`](Self::validate) rather than at registration, because
    /// a breeder may be registered before what it breeds.
    fn validate_breeder(&self, def: &EntityTypeDef) {
        let Some(brood) = &def.breeder else {
            return;
        };
        let owner = format!("entity type '{}' breeding '{}'", def.name, brood.breeds());
        assert!(brood.breeds() != def.name, "{owner} breeds its own type");
        let bred = self
            .entity(brood.breeds())
            .unwrap_or_else(|| panic!("{owner} names a type that is not registered"));
        let location = bred
            .location
            .unwrap_or_else(|| panic!("{owner} names a type with no location"));
        assert!(!bred.can_move(), "{owner} names a type that can move");
        let attachment = bred
            .broodling
            .as_ref()
            .map(BroodlingDef::attachment)
            .unwrap_or_else(|| panic!("{owner} names a type that is no broodling"));
        let group = def
            .berths
            .as_ref()
            .and_then(|berths| berths.group(attachment.berths()))
            .unwrap_or_else(|| {
                panic!(
                    "{owner} seats it in berth group '{}', which the breeder does not declare",
                    attachment.berths()
                )
            });
        assert!(
            brood.limit() <= group.slots(),
            "{owner} keeps up to {} but berth group '{}' seats only {}",
            brood.limit(),
            attachment.berths(),
            group.slots()
        );
        assert!(
            location.size() == CellSize::ONE && location.span() == CellSize::ONE,
            "{owner} seats a type wider than one cell in a berth"
        );
        self.check_seated_layer(&owner, def, bred);
        // The forms the breeder changes into or through keep its brood seated
        // when they declare the group.
        for transition in &def.morphs {
            for form in transition
                .via_type()
                .into_iter()
                .chain([transition.into_type()])
            {
                if let Some(form) = self.entity(form)
                    && form
                        .berths
                        .as_ref()
                        .is_some_and(|berths| berths.group(attachment.berths()).is_some())
                {
                    self.check_seated_layer(&owner, form, bred);
                }
            }
        }
        assert_whole(brood.period(), &format!("{owner} period"));
        if let Quantity::Stat(stat) = brood.period() {
            assert!(
                def.base_stat(stat).is_some(),
                "{owner} reads its period from a stat the type does not carry"
            );
        }
    }

    /// Checks that a broodling type is bred by something: at least one
    /// registered breeder breeds it.
    ///
    /// Runs in [`validate`](Self::validate) rather than at registration, because
    /// the breeder may be registered after what it breeds.
    fn validate_broodling(&self, def: &EntityTypeDef) {
        if def.broodling.is_none() {
            return;
        }
        assert!(
            self.entities().any(|breeder| {
                breeder
                    .breeder
                    .as_ref()
                    .is_some_and(|brood| brood.breeds() == def.name)
            }),
            "entity type '{}' is a broodling, and no registered type breeds it",
            def.name
        );
    }

    /// Checks that every source a carrier's kind restricts itself to is a
    /// registered source of that kind.
    fn validate_harvest_sources(&self, def: &EntityTypeDef) {
        let Some(carrier) = &def.resource_carrier else {
            return;
        };
        for kind in carrier.kinds() {
            let data = carrier
                .harvest_data(kind)
                .expect("a carrier's kinds are the keys of its catalogue");
            // Every name must be something this registry knows, and must
            // reach a source of the kind being carried: a type that yields it,
            // or a tag some such type wears.
            let owner = format!("entity type '{}'", def.name);
            self.validate_kinds(&owner, &format!("harvests {kind} from"), data.sources());
            for named in data.sources().kinds() {
                let reaches_a_source = self.matching_one(named).any(|source| {
                    source
                        .resource_source
                        .as_ref()
                        .is_some_and(|resource| resource.kind() == kind)
                });
                assert!(
                    reaches_a_source,
                    "{owner} harvests {kind} from '{}', which is no {kind} source",
                    named.name()
                );
            }
        }
    }

    /// Checks that a type's docks stand clear of its own footprint and of each
    /// other, take registered annexes, and belong to a primary that stands
    /// still, can raise what it takes and attends the work from where it stands.
    fn validate_docks(&self, def: &EntityTypeDef) {
        // The bond is derived from where the primary stands, so a dock holds
        // still only if its primary does: a moving primary's anchor jumps a
        // whole cell whenever its position crosses a boundary.
        assert!(
            def.docks.is_empty() || !def.can_move(),
            "entity type '{}' offers docks but moves",
            def.name
        );

        // A primary raises its annex from where it stands, so it may attend the
        // site or leave it to itself — but it cannot go inside the work, be
        // consumed by it, or sit in its berths: each would take the primary off
        // the dock it is filling.
        // A type with no builder at all is answered for per dock below.
        if let Some(builder) = &def.builder
            && !def.docks.is_empty()
        {
            let attends = builder.attendance();
            assert!(
                matches!(
                    attends,
                    BuilderAttendance::Crew(WorkPresence::Present { .. })
                        | BuilderAttendance::Unattended
                ),
                "entity type '{}' offers docks but raises its sites as {}",
                def.name,
                match attends {
                    BuilderAttendance::Crew(WorkPresence::Hidden { .. }) => "a hidden builder",
                    BuilderAttendance::Crew(WorkPresence::Attached(_)) => "an attached builder",
                    BuilderAttendance::Consumed => "a builder consumed by its work",
                    BuilderAttendance::Crew(WorkPresence::Present { .. })
                    | BuilderAttendance::Unattended => unreachable!("admitted above"),
                }
            );
        }

        let mut anchors: BTreeSet<CellPos> = BTreeSet::new();
        for dock in &def.docks {
            assert!(
                anchors.insert(dock.at()),
                "entity type '{}' offers two docks at ({}, {})",
                def.name,
                dock.at().x,
                dock.at().y
            );
            self.validate_kinds(
                &format!("entity type '{}'", def.name),
                "docks",
                dock.accepts(),
            );
            // A type the filter names outright must be an annex: naming one
            // that could never dock is a mistake content can see. A tag or
            // `any` takes whatever among them is an annex and leaves the rest
            // standing, since otherwise "any annex" could not be said at all.
            if let Kinds::Only(named) = dock.accepts() {
                for kind in named {
                    let Kind::Type(type_name) = kind else {
                        continue;
                    };
                    assert!(
                        self.entity(type_name)
                            .is_some_and(|docked| docked.annex.is_some()),
                        "entity type '{}' docks '{type_name}', which is not an annex",
                        def.name
                    );
                }
            }
            let mut fillable = false;
            for annex in self
                .matching(dock.accepts())
                .filter(|annex| annex.annex.is_some())
            {
                fillable = true;
                let type_name = annex.name.as_str();
                assert!(
                    def.builder
                        .as_ref()
                        .is_some_and(|builder| builder.can_build(type_name)),
                    "entity type '{}' docks '{type_name}' but cannot raise it",
                    def.name
                );
            }
            assert!(
                fillable,
                "entity type '{}' offers a dock at ({}, {}) that names no annex",
                def.name,
                dock.at().x,
                dock.at().y
            );
        }
        // The cells a body spans differ between the movement models where it
        // declares a circle, so the docks' ground is checked on each.
        self.validate_dock_ground(def, LocationDef::size);
        self.validate_dock_ground(def, LocationDef::span);
    }

    /// Checks that a type's docks stand clear of its own footprint and that
    /// whatever stands in one dock leaves every other free, each footprint
    /// spanning the cells `size_of` reads from its location.
    fn validate_dock_ground(&self, def: &EntityTypeDef, size_of: fn(&LocationDef) -> CellSize) {
        let size = size_of(&def.location.expect("validated content defines a location"));
        // The footprints an annex could take are compared, not only the cells
        // their anchors sit on. The types one dock accepts are alternatives,
        // so only different docks are held against each other.
        let mut taken: Vec<(CellRect, &str)> = Vec::new();
        for dock in &def.docks {
            let at = dock.at();
            assert!(
                at.x >= size.width || at.y >= size.height,
                "entity type '{}' offers a dock at ({}, {}), inside its own footprint",
                def.name,
                at.x,
                at.y
            );
            let mut this_dock: Vec<(CellRect, &str)> = Vec::new();
            for annex in self
                .matching(dock.accepts())
                .filter(|annex| annex.annex.is_some())
            {
                let type_name = annex.name.as_str();
                let rect = CellRect::new(
                    at,
                    size_of(
                        &annex
                            .location
                            .expect("validated content defines a location"),
                    ),
                );
                if let Some((_, other)) = taken
                    .iter()
                    .find(|&&(standing, _)| standing.intersects(rect))
                {
                    panic!(
                        "entity type '{}' docks '{type_name}' at ({}, {}), over the ground '{other}' stands on",
                        def.name, at.x, at.y
                    );
                }
                this_dock.push((rect, type_name));
            }
            taken.extend(this_dock);
        }
    }

    /// Checks that an annex is a building that rises and holds the cells it
    /// stands on, carries the stat any fade it declares moves, and fits some
    /// registered dock.
    fn validate_annex(&self, def: &EntityTypeDef) {
        let Some(annex) = def.annex else { return };
        assert!(def.rise.is_some(), "annex '{}' never rises", def.name);
        // A fade drains the health pool, which carries its drain beside it.
        if let AloneConduct::Standing {
            life: AnnexLife::Fades { .. },
            ..
        } = annex.alone()
        {
            assert!(
                def.has_pool(PoolId::HEALTH),
                "annex '{}' fades but has no health pool",
                def.name
            );
        }
        assert!(!def.can_move(), "annex '{}' moves", def.name);
        assert!(
            def.location
                .expect("validated content defines a location")
                .solidity()
                .claims_cells(),
            "annex '{}' does not claim the cells it stands on",
            def.name
        );
        assert!(
            def.has_pool(PoolId::HEALTH),
            "annex '{}' has no health pool",
            def.name
        );
        let docked = self
            .defs
            .iter()
            .any(|primary| primary.docks.iter().any(|dock| dock.accepts().admits(def)));
        assert!(docked, "annex '{}' fits no registered dock", def.name);
    }

    /// Checks that a type raised over a resource source names a registered
    /// source of the kind the type itself yields, on the same footprint and the
    /// same layers, on terrain the type's own domain takes, that does not
    /// stand underfoot.
    fn validate_overbuilds(&self, def: &EntityTypeDef) {
        let Some(over) = &def.overbuilds else { return };
        let source = self.entity(over).unwrap_or_else(|| {
            panic!(
                "entity type '{}' overbuilds '{over}', which is not registered",
                def.name
            )
        });
        let yielded = source.resource_source.as_ref().unwrap_or_else(|| {
            panic!(
                "entity type '{}' overbuilds '{over}', which is not a resource source",
                def.name
            )
        });
        let own = def.resource_source.as_ref().unwrap_or_else(|| {
            panic!(
                "entity type '{}' overbuilds '{over}' but is not a resource source itself",
                def.name
            )
        });
        assert!(
            own.kind() == yielded.kind(),
            "entity type '{}' yields {} but overbuilds '{over}', which yields {}",
            def.name,
            own.kind(),
            yielded.kind()
        );
        let (standing, under) = (
            def.location.expect("validated content defines a location"),
            source
                .location
                .expect("validated content defines a location"),
        );
        assert!(
            standing.size() == under.size() && standing.span() == under.span(),
            "entity type '{}' overbuilds '{over}' on a footprint of another size",
            def.name
        );
        assert!(
            def.location.map(|location| location.occupies())
                == source.location.map(|location| location.occupies()),
            "entity type '{}' overbuilds '{over}', which occupies other layers",
            def.name
        );
        if let (Some(own), Some(yielded)) = (def.location, source.location) {
            let source_terrains = self.domain_terrains(&yielded);
            assert!(
                source_terrains & self.domain_terrains(&own) == source_terrains,
                "entity type '{}' overbuilds '{over}', whose domain takes terrain its own refuses",
                def.name
            );
        }
        match source.location.map(|location| location.solidity()) {
            Some(Solidity::Underfoot) => panic!(
                "entity type '{}' overbuilds '{over}', which stands underfoot",
                def.name
            ),
            Some(Solidity::Solid | Solidity::Passable) | None => {}
        }
    }

    /// Checks that every type in the definition's build catalogue is a
    /// registered type that rises.
    fn validate_builds(&self, def: &EntityTypeDef) {
        let Some(builder) = &def.builder else { return };

        for type_name in builder.builds() {
            let rises = self
                .entity(type_name)
                .is_some_and(|built| built.rise.is_some());
            assert!(
                rises,
                "entity type '{}' builds '{type_name}', which is not a registered type that rises",
                def.name
            );
        }
    }

    /// Checks that `modifiers` move pool maxima exactly when they declare a
    /// pool shift: a set of stats names no pool's maximum, a set of pool
    /// maxima names nothing else.
    fn check_pool_shift(&self, owner: &str, modifiers: &EntityModifiers) {
        let is_maximum = |modifier: &&EntityModifier| {
            self.pool_role_of(modifier.stat)
                .is_some_and(|(_, role)| match role {
                    PoolRole::Maximum => true,
                    PoolRole::Regen | PoolRole::Drain => false,
                })
        };
        let stat_name = |modifier: &EntityModifier| {
            self.entity_stat_name(modifier.stat)
                .expect("a modifier names a registered stat")
        };
        match modifiers {
            EntityModifiers::Stats(modifiers) => {
                if let Some(modifier) = modifiers.iter().find(is_maximum) {
                    panic!(
                        "{owner} moves '{}' but declares no pool shift",
                        stat_name(modifier)
                    );
                }
            }
            EntityModifiers::PoolMaximums { modifiers, .. } => {
                if let Some(modifier) = modifiers.iter().find(|modifier| !is_maximum(modifier)) {
                    panic!(
                        "{owner} declares a pool shift but moves '{}', no pool maximum",
                        stat_name(modifier)
                    );
                }
            }
        }
    }

    /// Checks each pool `def` declares: registered, given a maximum above 0,
    /// filling the stats its registration names, and starting where its pool
    /// can start.
    fn check_pools(&self, def: &EntityTypeDef) {
        for declaration in def.base_stats.pools() {
            let pool = declaration.id();
            assert!(
                pool.index() < self.pool_defs.len(),
                "entity type '{}' declares an unregistered pool",
                def.name
            );
            let name = self.pool_name(pool);
            assert!(
                declaration.maximum() > FixedU64::ZERO,
                "entity type '{}' declares the {name} pool with a maximum of 0",
                def.name
            );
            let pool_def = self.pool_def(pool);
            let registered = [
                pool_def.maximum_stat(),
                pool_def.regen_stat(),
                pool_def.drain_stat(),
            ];
            assert!(
                declaration
                    .stats()
                    .iter()
                    .map(|filled| filled.stat)
                    .eq(registered),
                "entity type '{}' declares the {name} pool over stats it does not name",
                def.name
            );
            declaration.validate_initial(
                declaration.initial(),
                &format!(
                    "entity type '{}' starts the {name} pool's initial",
                    def.name
                ),
            );
        }
    }

    /// Checks how a rising entity of `def` holds its pools: each pool the
    /// type declares named and nothing else, a pool following the work
    /// starting where the pool can start and below its whole maximum, and
    /// health never gained only once risen.
    fn check_rise(&self, def: &EntityTypeDef) {
        let Some(rise) = &def.rise else {
            return;
        };
        for (pool, _) in rise.pools() {
            assert!(
                def.base_stats.pool(pool).is_some(),
                "entity type '{}' says how it holds a pool it does not declare while rising",
                def.name
            );
        }
        for declaration in def.base_stats.pools() {
            let name = self.pool_name(declaration.id());
            match rise.pool(declaration.id()) {
                None => panic!(
                    "entity type '{}' does not say how it holds the {name} pool while rising",
                    def.name
                ),
                Some(RisePool::Initial) => {}
                Some(RisePool::FollowsWork(initial)) => {
                    let start = PoolInitial::from(initial);
                    declaration.validate_initial(
                        start,
                        &format!(
                            "entity type '{}' starts the {name} pool following the work",
                            def.name
                        ),
                    );
                    assert!(
                        start.under(declaration.maximum()) < declaration.maximum(),
                        "entity type '{}' has the {name} pool follow the work from its whole maximum; let it start at its initial",
                        def.name
                    );
                }
                Some(RisePool::GainedOnRisen) if declaration.id() == PoolId::HEALTH => panic!(
                    "entity type '{}' gains the health pool only once risen",
                    def.name
                ),
                Some(RisePool::GainedOnRisen) => {}
            }
        }
    }

    /// Checks that no stat `def` writes on its own belongs to a pool, whichever
    /// was registered first: a pool's stats come only from declaring the pool.
    fn validate_pool_stats(&self, def: &EntityTypeDef) {
        for (stat, _) in def.base_stats.own() {
            if let Some((pool, _)) = self.pool_role_of(stat) {
                panic!(
                    "entity type '{}' declares '{}', which belongs to the {} pool; declare the pool",
                    def.name,
                    self.entity_stat_name(stat)
                        .expect("a pool names registered stats"),
                    self.pool_name(pool)
                );
            }
        }
    }

    /// Checks that every pool in `named` is one `to` carries and one of
    /// `left` carried.
    fn check_carried(
        &self,
        owner: &str,
        landing: &str,
        left: &[&str],
        to: &str,
        named: impl Iterator<Item = PoolId>,
    ) {
        let carries = |name: &str, pool: PoolId| {
            self.entity(name)
                .unwrap_or_else(|| panic!("{owner} names a type that is not registered"))
                .has_pool(pool)
        };
        for pool in named {
            assert!(
                carries(to, pool),
                "{owner} carries the {} pool on its {landing}, which '{to}' does not have",
                self.pool_name(pool)
            );
            assert!(
                left.iter().any(|&from| carries(from, pool)),
                "{owner} carries the {} pool on its {landing}, which none of {} had",
                self.pool_name(pool),
                left.iter()
                    .map(|from| format!("'{from}'"))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
    }

    /// Checks that every pool is made of three registered stats, and that no
    /// stat belongs to two pools or plays two roles in one.
    fn validate_pools(&self) {
        let mut claimed: Vec<(EntityStatId, PoolId)> = Vec::new();
        for (pool, def) in self.pool_defs() {
            for stat in [def.maximum_stat(), def.regen_stat(), def.drain_stat()] {
                let name = self.pool_name(pool);
                let stat_name = self
                    .entity_stat_name(stat)
                    .unwrap_or_else(|| panic!("the {name} pool names an unregistered stat"));
                if let Some(&(_, other)) = claimed.iter().find(|&&(claimed, _)| claimed == stat) {
                    panic!(
                        "the {name} pool names '{stat_name}', which already belongs to the {} pool",
                        self.pool_name(other)
                    );
                }
                claimed.push((stat, pool));
            }
        }
    }

    /// Every registered pool, in registration order.
    fn pool_defs(&self) -> impl Iterator<Item = (PoolId, &PoolDef)> + '_ {
        self.pool_defs
            .iter()
            .enumerate()
            .map(|(index, def)| (PoolId::from_index(index), def))
    }

    /// Checks that `field` spreads on the layer of `def`'s domain, the layer
    /// its bodies are in; `whose` names who reads the field for `def`. A type
    /// with no location has no body on any layer.
    fn check_spreads_on(&self, whose: &str, field: FieldId, def: &EntityTypeDef) {
        if let Some(location) = &def.location {
            let layer = self.domain_def(location.domain()).layer();
            assert!(
                self.field_def(field).spreads_on() & layer != LayerMask::EMPTY,
                "{whose} field '{}', which does not spread on layer {layer}, its domain's",
                self.field_name(field)
                    .expect("a field read for a type is registered")
            );
        }
    }

    /// Checks that `seated`, sitting in a berth of `host`, stands on its host's
    /// layer, its domain's; `whose` names who seats it. A type with no location
    /// stands on no layer.
    fn check_seated_layer(&self, whose: &str, host: &EntityTypeDef, seated: &EntityTypeDef) {
        let layer = |def: &EntityTypeDef| {
            def.location
                .map(|location| self.domain_def(location.domain()).layer())
        };
        if let (Some(host_layer), Some(seated_layer)) = (layer(host), layer(seated)) {
            assert!(
                host_layer == seated_layer,
                "{whose} seats '{}' on layer {seated_layer} in a berth of '{}' on layer {host_layer}",
                seated.name,
                host.name
            );
        }
    }

    /// The terrains the domain of `location` takes.
    fn domain_terrains(&self, location: &LocationDef) -> TerrainMask {
        self.domain_def(location.domain()).terrains().mask(self)
    }
}

/// How a requirement reads a stat its holder's own modifiers might move.
enum Judged {
    /// It reads the stat itself, or the maximum a share of a pool is taken of:
    /// any modifier on it is refused.
    Read,
    /// It reads an amount of the pool the stat caps: a share or difference
    /// shift moving it the way that fails the requirement is refused — up
    /// where a higher amount fails, down where a lower one does.
    Capping(Rising),
}

/// What a higher amount of a pool does to a requirement reading it.
#[derive(Clone, Copy)]
enum Rising {
    /// It fails the requirement.
    Fails,
    /// It keeps the requirement met.
    Holds,
}

/// Which way a modifier moves a pool's maximum.
#[derive(Clone, Copy)]
enum Direction {
    /// Up, or not at all.
    Raising,
    /// Down.
    Lowering,
}

/// Whether a requirement stands as written or turned around by `unless`.
#[derive(Clone, Copy)]
enum Negation {
    /// As written.
    Plain,
    /// Under an odd number of `unless`.
    Negated,
}

/// The stats `requirement` judges, and how — `negation` saying whether it
/// stands under an odd number of `unless`.
fn judged_stats(
    requirement: &Requirement,
    negation: Negation,
    out: &mut Vec<(EntityStatId, Judged)>,
) {
    let capping =
        |threshold: &Threshold| {
            Judged::Capping(match (threshold, negation) {
                (Threshold::Under(_), Negation::Plain)
                | (Threshold::AtLeast(_), Negation::Negated) => Rising::Fails,
                (Threshold::AtLeast(_), Negation::Plain)
                | (Threshold::Under(_), Negation::Negated) => Rising::Holds,
            })
        };
    match requirement {
        Requirement::All(items) | Requirement::Any(items) => {
            for item in items {
                judged_stats(item, negation, out);
            }
        }
        Requirement::Unless(item) => {
            let flipped = match negation {
                Negation::Plain => Negation::Negated,
                Negation::Negated => Negation::Plain,
            };
            judged_stats(item, flipped, out);
        }
        Requirement::Health(Bound::Share(_)) => out.push((EntityStatId::MAX_HEALTH, Judged::Read)),
        Requirement::Energy(Bound::Share(_)) => out.push((EntityStatId::MAX_ENERGY, Judged::Read)),
        Requirement::Health(Bound::Amount(threshold)) => {
            out.push((EntityStatId::MAX_HEALTH, capping(threshold)))
        }
        Requirement::Energy(Bound::Amount(threshold)) => {
            out.push((EntityStatId::MAX_ENERGY, capping(threshold)))
        }
        Requirement::Stat { stat, .. } => out.push((*stat, Judged::Read)),
        Requirement::EntityType(_)
        | Requirement::Tag(_)
        | Requirement::Research(_)
        | Requirement::Annexed(_)
        | Requirement::Risen
        | Requirement::Idle
        | Requirement::IdleFor(_)
        | Requirement::UnhurtFor(_)
        | Requirement::Over { .. } => {}
    }
}

/// Whether a modifier of `modifiers` on the stat `judgment` reads moves what
/// it reads: the stat itself, or the amount of the pool it caps by share or
/// difference.
fn moves_judged(modifiers: &EntityModifiers, judgment: &Judged) -> bool {
    match judgment {
        Judged::Read => true,
        Judged::Capping(_) => match modifiers {
            EntityModifiers::PoolMaximums {
                pool_shift: PoolShift::Share | PoolShift::Difference,
                ..
            } => true,
            EntityModifiers::PoolMaximums {
                pool_shift: PoolShift::Clamp,
                ..
            }
            | EntityModifiers::Stats(_) => false,
        },
    }
}

/// A path from `start` back to it along `feeds` among `count` nodes, through
/// at least one other node, if there is one.
fn loop_through(
    start: usize,
    count: usize,
    feeds: &impl Fn(usize, usize) -> bool,
) -> Option<Vec<usize>> {
    let mut path = vec![start];
    let mut visited = vec![false; count];
    visited[start] = true;
    walk_back_to(start, start, count, feeds, &mut path, &mut visited).then_some(path)
}

/// Extends `path` from `at` until it reaches `start` again, depth first.
fn walk_back_to(
    start: usize,
    at: usize,
    count: usize,
    feeds: &impl Fn(usize, usize) -> bool,
    path: &mut Vec<usize>,
    visited: &mut [bool],
) -> bool {
    for next in 0..count {
        if !feeds(at, next) {
            continue;
        }
        if next == start && path.len() > 1 {
            path.push(start);
            return true;
        }
        if visited[next] {
            continue;
        }
        visited[next] = true;
        path.push(next);
        if walk_back_to(start, next, count, feeds, path, visited) {
            return true;
        }
        path.pop();
    }
    false
}

/// Something a type holds on a requirement, as the loop check reads it.
struct RequirementHolder {
    /// What it is, in a refusal.
    name: String,
    /// The stats its requirement judges, and how.
    judged: Vec<(EntityStatId, Judged)>,
    /// What it does while it holds.
    effects: Vec<EntityEffect>,
}

/// A field `required` requires and `forbidden` forbids, if any: such a pair
/// admits no footprint.
fn contradicted_field(
    required: &[FieldPlacement],
    forbidden: &[FieldPlacement],
) -> Option<FieldId> {
    required.iter().find_map(|wanted| match *wanted {
        FieldPlacement::Requires { field, .. } => forbidden
            .iter()
            .any(|banned| match *banned {
                FieldPlacement::Forbids { field: barred } => barred == field,
                FieldPlacement::Requires { .. } => false,
            })
            .then_some(field),
        FieldPlacement::Forbids { .. } => None,
    })
}

/// Panics unless `quantity`, a whole count or a duration in ticks, declares a
/// whole number when it is a constant; a stat passes.
fn assert_whole(quantity: Quantity, what: &str) {
    match quantity {
        Quantity::Constant(value) => assert!(
            value.frac() == FixedU64::ZERO,
            "{what} {value} is not a whole number"
        ),
        Quantity::Stat(_) => {}
    }
}

/// Panics with `message` unless `def` carries the stat `quantity` names; a
/// constant passes.
fn require_stat_carried(def: &EntityTypeDef, quantity: Quantity, message: impl FnOnce() -> String) {
    match quantity {
        Quantity::Stat(stat) => assert!(def.base_stat(stat).is_some(), "{}", message()),
        Quantity::Constant(_) => {}
    }
}

/// Panics with `message` unless `def` carries the stat the gap of `area`
/// names; `Inside` and a constant gap pass.
fn require_area_stat_carried(def: &EntityTypeDef, area: Area, message: impl FnOnce() -> String) {
    match area {
        Area::Around(quantity) => require_stat_carried(def, quantity, message),
        Area::Inside => {}
    }
}
