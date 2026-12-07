//! The content-DSL binding: `define_*` host functions and the table readers
//! that map an entity table onto the [`EntityTypeDef`] builder.

use ferrets_geometry::{cell_pos::CellPos, cell_size::CellSize};
use std::{cell::RefCell, collections::BTreeMap, rc::Rc};

use ferrets_content::{
    annex::{AloneConduct, AnnexClaim, AnnexLife},
    area::Area,
    attack::{Delivery, Slain, Weapon},
    berths::BerthGroup,
    brood::{Lingering, OrphanFate},
    build::BuilderAttendance,
    cost::Cost,
    detection::Detection,
    domain::DomainDef,
    dying::{Bequest, LeftBy},
    entity_buffs::{EntityBuffDef, Lasting},
    entity_effect::EntityEffect,
    entity_modifiers::EntityModifiers,
    entity_stats::EntityStatId,
    entity_type_def::EntityTypeDef,
    field::{
        Emission, FieldDecay, FieldDef, FieldEffect, FieldGrowth, FieldId, FieldPlacement,
        FieldSourceDef, FieldWatch,
    },
    gateway::{GatewayDef, Joins},
    holder::Holder,
    kinds::{Kind, Kinds},
    layer::LayerLevel,
    location::{Occupancy, Outline},
    morph::{MorphCourse, MorphInterrupted, MorphReason, MorphTransition, ViaInterrupted},
    movement::{MovementDef, Precedence},
    network::NetworkDef,
    player_buffs::PlayerBuffDef,
    pool::{Pool, PoolInitial},
    pool_def::PoolId,
    price::Price,
    projectile::ProjectileDef,
    quantity::Quantity,
    registry::ContentRegistry,
    relation::Relations,
    repair::{RepairCost, RepairRate},
    requirement::{Bound, Requirement, Threshold},
    research::{ResearchDef, ResearchId},
    resource::{Banking, HarvestData},
    rise::{RisePool, RisePoolInitial},
    sight_block::SightBlock,
    skills::{
        AimParty, Away, CasterParty, Casting, Count, EntityCastEffect, FromAimTo, FromCasterTo,
        Gathering, Journey, PaymentPoint, PlayerCastEffect, Reach, Recipient, SkillCaster,
        SkillDef, Spot, SummonAt, Whom,
    },
    splash::SplashDef,
    stand::StandingAct,
    stats::{EntityModifier, ModifierOp, PlayerModifier},
    terrains::Terrains,
    transport::TransporterDef,
    tunnel::{Passage, TunnelDef},
    turret::{TurretDef, TurretMount, TurretStats, WeaponConduct},
    work::{Attachment, BerthStance, CrewLimit, WorkPresence},
};
use ferrets_math::{FixedI64, FixedU64, fixed_vec2::FixedVec2};
use ferrets_nav_grid::{layer_id::LayerId, layer_mask::LayerMask, terrain_mask::TerrainMask};
use mlua::{Lua, Table, Value};

use crate::{content, engine::lua::read_only, error::ScriptError};

/// The keys a requirement table may name, one of them each.
const REQUIREMENT_KEYS: [&str; 13] = [
    "all",
    "any",
    "unless",
    "entity_type",
    "tag",
    "research",
    "annexed",
    "health",
    "energy",
    "stat",
    "idle_for",
    "unhurt_for",
    "over",
];

/// A requirement table as written: one requirement naming its key, or a bare
/// list of them.
enum Group {
    /// A table naming one requirement key.
    One(Requirement),
    /// A bare list, every entry of which holds.
    List(Vec<Requirement>),
}

/// Installs the read-only named sets of relations `RELATIONS.FRIENDLY` and
/// `RELATIONS.EVERY`, each read as a fresh list, and the `define_*` globals,
/// each registering into `registry` — the one assigner of every derived id,
/// so what a script observes (the layer id `define_layer` returns) is what
/// the finished registry holds.
pub(super) fn register(lua: &Lua, registry: &Rc<RefCell<ContentRegistry>>) -> mlua::Result<()> {
    let globals = lua.globals();

    let relations = read_only::table(lua, "RELATIONS", |lua, name| {
        let relations = match name {
            "FRIENDLY" => Relations::FRIENDLY,
            "EVERY" => Relations::EVERY,
            _ => return None,
        };
        Some(
            lua.create_sequence_from(content::relation_names(relations))
                .map(Value::Table),
        )
    })?;
    globals.set("RELATIONS", relations)?;

    let races = Rc::clone(registry);
    globals.set(
        "define_race",
        lua.create_function(move |_, name: String| {
            races.borrow_mut().register_race(name);
            Ok(())
        })?,
    )?;

    let resources = Rc::clone(registry);
    globals.set(
        "define_resource",
        lua.create_function(move |_, kind: String| {
            resources.borrow_mut().register_resource(kind);
            Ok(())
        })?,
    )?;

    let tags = Rc::clone(registry);
    globals.set(
        "define_tag",
        lua.create_function(move |_, tag: String| {
            tags.borrow_mut().register_tag(tag);
            Ok(())
        })?,
    )?;

    let layers = Rc::clone(registry);
    globals.set(
        "define_layer",
        lua.create_function(move |_, (name, table): (String, Table)| {
            let level = required::<Value>(&table, "level")
                .and_then(|level| parse_layer_level(&level))
                .map_err(mlua::Error::external)?;
            // A layer spanning levels says whose sight its relief blocks; a
            // layer at one level has no relief and need not say.
            let relief_blocks = match level {
                LayerLevel::Range { .. } => required::<Vec<String>>(&table, "relief_blocks"),
                LayerLevel::At(_) => {
                    optional::<Vec<String>>(&table, "relief_blocks").map(Option::unwrap_or_default)
                }
            }
            .map_err(mlua::Error::external)?;
            let relief_blocks: Vec<&str> = relief_blocks.iter().map(String::as_str).collect();
            Ok(*layers
                .borrow_mut()
                .register_layer(name, level, &relief_blocks))
        })?,
    )?;

    let lookup = Rc::clone(registry);
    globals.set(
        "layer_id",
        lua.create_function(move |_, name: String| match lookup.borrow().layer(&name) {
            Some(id) => Ok(*id),
            None => Err(mlua::Error::external(ScriptError::ContentError(format!(
                "layer '{name}' is not defined"
            )))),
        })?,
    )?;

    let terrains = Rc::clone(registry);
    globals.set(
        "define_terrain",
        lua.create_function(move |_, name: String| {
            Ok(*terrains.borrow_mut().register_terrain(name))
        })?,
    )?;

    let domains = Rc::clone(registry);
    globals.set(
        "define_domain",
        lua.create_function(move |_, (name, table): (String, Table)| {
            let domain = parse_domain(&table).map_err(mlua::Error::external)?;
            domains.borrow_mut().register_domain(name, domain);
            Ok(())
        })?,
    )?;

    let fields = Rc::clone(registry);
    globals.set(
        "define_field",
        lua.create_function(move |_, (name, table): (String, Table)| {
            let field = parse_field(&table).map_err(mlua::Error::external)?;
            fields.borrow_mut().register_field(name, field);
            Ok(())
        })?,
    )?;

    let networks = Rc::clone(registry);
    globals.set(
        "define_network",
        lua.create_function(move |_, (name, table): (String, Table)| {
            let network = parse_network(&table).map_err(mlua::Error::external)?;
            networks.borrow_mut().register_network(name, network);
            Ok(())
        })?,
    )?;

    let tunnels = Rc::clone(registry);
    globals.set(
        "define_tunnel",
        lua.create_function(move |_, (name, table): (String, Table)| {
            let tunnel = parse_tunnel(&table).map_err(mlua::Error::external)?;
            tunnels.borrow_mut().register_tunnel(name, tunnel);
            Ok(())
        })?,
    )?;

    let stats = Rc::clone(registry);
    globals.set(
        "define_entity_stat",
        lua.create_function(move |_, (name, floor): (String, Value)| {
            let floor = fixed_value("entity stat floor", &floor).map_err(mlua::Error::external)?;
            stats.borrow_mut().register_entity_stat(name, floor);
            Ok(())
        })?,
    )?;

    let player_stats = Rc::clone(registry);
    globals.set(
        "define_player_stat",
        lua.create_function(move |_, name: String| {
            player_stats.borrow_mut().register_player_stat(name);
            Ok(())
        })?,
    )?;

    let entity_buffs = Rc::clone(registry);
    globals.set(
        "define_entity_buff",
        lua.create_function(move |_, (name, table): (String, Table)| {
            let buff =
                parse_entity_buff(&table, &entity_buffs.borrow()).map_err(mlua::Error::external)?;
            entity_buffs.borrow_mut().register_entity_buff(name, buff);
            Ok(())
        })?,
    )?;

    let player_buffs = Rc::clone(registry);
    globals.set(
        "define_player_buff",
        lua.create_function(move |_, (name, table): (String, Table)| {
            let buff =
                parse_player_buff(&table, &player_buffs.borrow()).map_err(mlua::Error::external)?;
            player_buffs.borrow_mut().register_player_buff(name, buff);
            Ok(())
        })?,
    )?;

    let projectiles = Rc::clone(registry);
    globals.set(
        "define_projectile",
        lua.create_function(move |_, (name, table): (String, Table)| {
            let projectile = parse_projectile(&table).map_err(mlua::Error::external)?;
            projectiles
                .borrow_mut()
                .register_projectile(name, projectile);
            Ok(())
        })?,
    )?;

    let turrets = Rc::clone(registry);
    globals.set(
        "define_turret",
        lua.create_function(move |_, (name, table): (String, Table)| {
            let turret = parse_turret(&table, &turrets.borrow()).map_err(mlua::Error::external)?;
            turrets.borrow_mut().register_turret(name, turret);
            Ok(())
        })?,
    )?;

    let skills = Rc::clone(registry);
    globals.set(
        "define_skill",
        lua.create_function(move |_, (name, table): (String, Table)| {
            let skill = parse_skill(&table, &skills.borrow()).map_err(mlua::Error::external)?;
            skills.borrow_mut().register_skill(name, skill);
            Ok(())
        })?,
    )?;

    let researches = Rc::clone(registry);
    globals.set(
        "define_research",
        lua.create_function(move |_, (name, table): (String, Table)| {
            let research =
                parse_research(&table, &researches.borrow()).map_err(mlua::Error::external)?;
            researches.borrow_mut().register_research(name, research);
            Ok(())
        })?,
    )?;

    let entities = Rc::clone(registry);
    globals.set(
        "define_entity",
        lua.create_function(move |_, (name, table): (String, Table)| {
            let def =
                build_entity(&name, &table, &entities.borrow()).map_err(mlua::Error::external)?;
            entities.borrow_mut().register(def);
            Ok(())
        })?,
    )?;

    Ok(())
}

/// Builds one entity type from its Lua table, mapping each present field onto the
/// corresponding [`EntityTypeDef`] builder.
fn build_entity(
    name: &str,
    table: &Table,
    registry: &ContentRegistry,
) -> crate::Result<EntityTypeDef> {
    let mut def = EntityTypeDef::new(name);

    if let Some(race) = optional::<String>(table, "race")? {
        def = def.with_race(race);
    }

    let location = required::<Table>(table, "location")?;
    let domain = required::<String>(&location, "domain")?;
    let domain = registry
        .domain(&domain)
        .ok_or_else(|| ScriptError::ContentError(format!("domain '{domain}' is not defined")))?;
    let solidity = required::<String>(&location, "solidity")?;
    // A body occupies its domain's layer, and any further layers its
    // location names.
    let occupies = match optional::<u32>(&location, "occupies")? {
        None => LayerMask::from(registry.domain_def(domain).layer()),
        Some(layers) => LayerMask::from(layers),
    };
    def = def.with_location(
        domain,
        cell_size(&location)?,
        content::solidity(&solidity)?,
        parse_occupancy(&required::<Value>(&location, "occupancy")?)?,
        occupies,
    );
    def.movement = optional::<Table>(table, "movement")?
        .map(|movement| parse_movement(&movement, registry))
        .transpose()?;

    if let Some(stats) = optional::<Table>(table, "stats")? {
        for (stat, value) in parse_stats(&stats, registry)? {
            def = def.with_stat(stat, value);
        }
    }
    if let Some(pools) = optional::<Table>(table, "pools")? {
        for pool in parse_pools(&pools, registry)? {
            def = def.with_pool(pool);
        }
    }
    if let Some(dying) = optional::<Table>(table, "dying")? {
        let leaves = parse_leaves(&dying)?;
        def = match optional::<u32>(&dying, "time")? {
            Some(time) => def.with_dying(time, leaves),
            None => def.with_leaves(leaves),
        };
    }
    if let Some(price) = optional::<Table>(table, "price")? {
        def = def.with_price(pairs::<u32>(&price, "price")?);
    }
    if let Some(train_time) = optional::<u32>(table, "train_time")? {
        def = def.with_train_time(train_time);
    }
    if let Some(rise) = optional::<Table>(table, "rise")? {
        let (time, pools) = parse_rise(&rise, registry)?;
        def = def.with_rise(time, pools);
    }
    if let Some(trainer) = optional::<Table>(table, "trainer")? {
        def = def.with_trainer(required::<Vec<String>>(&trainer, "trains")?);
    }
    if let Some(warper) = optional::<Table>(table, "warper")? {
        def = def.with_warper(
            required::<Vec<String>>(&warper, "warps")?,
            parse_field_placement(&required::<Vec<Table>>(&warper, "within")?, registry)?,
            content::landing(&required::<String>(&warper, "landing")?)?,
        );
    }
    def.holder = parse_holder(table, registry)?;
    if let Some(researcher) = optional::<Vec<String>>(table, "researcher")? {
        let ids = researcher
            .iter()
            .map(|name| {
                registry.research(name).ok_or_else(|| {
                    ScriptError::ContentError(format!("research '{name}' is not defined"))
                })
            })
            .collect::<crate::Result<Vec<_>>>()?;
        def = def.with_researcher(ids);
    }
    let requires = parse_requires(table, registry)?;
    if !requires.is_empty() {
        def = def.with_requires(requires);
    }
    if let Some(builder) = optional::<Table>(table, "builder")? {
        let builds = required::<Vec<String>>(&builder, "builds")?;
        let attendance = required::<Value>(&builder, "attendance")?;
        def = def.with_builder(builds, builder_attendance(&attendance)?);
    }
    if let Some(repairer) = optional::<Table>(table, "repairer")? {
        let repairs = parse_kinds(&required::<Value>(&repairer, "repairs")?, "repairs")?;
        let presence = required::<Value>(&repairer, "presence")?;
        // Off unless declared, and an omitted patience waits indefinitely.
        let self_repair = optional::<bool>(&repairer, "self_repair")?.unwrap_or(false);
        let patience = optional::<u32>(&repairer, "patience")?;
        def = def.with_repairer(
            repairs,
            parse_repair_rate(&repairer)?,
            work_presence(&presence)?,
            self_repair,
            parse_repair_cost(&repairer)?,
            patience,
        );
    }
    if let Some(ratio) = optional::<String>(table, "repair_ratio")? {
        def = def.with_repair_ratio(content::fixed(&ratio)?);
    }
    if let Some(source) = optional::<Table>(table, "resource_source")? {
        let kind = required::<String>(&source, "kind")?;
        let depletion = required::<String>(&source, "depletion")?;
        def = def.with_resource_source(kind, content::depletion(&depletion)?);
    }
    if let Some(carrier) = optional::<Table>(table, "resource_carrier")? {
        def = def.with_resource_carrier(harvest_kinds(&carrier)?);
    }
    if let Some(storage) = optional::<Vec<String>>(table, "resource_storage")? {
        def = def.with_resource_storage(storage);
    }
    if let Some(berths) = optional::<Table>(table, "berths")? {
        def = def.with_berths(berth_groups(&berths)?);
    }
    if let Some(over) = optional::<String>(table, "overbuilds")? {
        def = def.with_overbuilds(over);
    }
    if let Some(docks) = optional::<Vec<Table>>(table, "docks")? {
        def = def.with_docks(parse_docks(docks)?);
    }
    if let Some(annex) = optional::<Table>(table, "annex")? {
        let (alone, claim) = parse_annex(&annex)?;
        def = def.with_annex(alone, claim);
    }
    if let Some(brood) = optional::<Table>(table, "breeder")? {
        let breeds = required::<String>(&brood, "breeds")?;
        let period = parse_quantity(
            "brood period",
            "tick",
            &required::<Value>(&brood, "period")?,
            registry,
        )?;
        let limit = required::<usize>(&brood, "limit")?;
        let initial = optional::<usize>(&brood, "initial")?.unwrap_or(0);
        let orphans = orphan_fate(&required::<Value>(&brood, "orphans")?)?;
        def = def.with_breeder(breeds, period, limit, initial, orphans);
    }
    if let Some(broodling) = optional::<Table>(table, "broodling")? {
        def = def.with_broodling(attachment(&broodling)?);
    }
    if let Some(tags) = optional::<Vec<String>>(table, "tags")? {
        def = def.with_tags(tags);
    }
    if let Some(selection) = optional::<Table>(table, "selection")? {
        let priority = optional::<u32>(&selection, "priority")?.unwrap_or(0);
        let class = optional::<String>(&selection, "class")?;
        def = def.with_selection(priority, class.as_deref());
    }
    if let Some(bonuses) = optional::<Table>(table, "bonus_damage_vs")? {
        def = def.with_bonus_damage_vs(pairs::<u32>(&bonuses, "bonus_damage_vs")?);
    }
    // One block, because a weapon is one thing the body either points or does
    // not: what it reaches, how its hit travels, what it spreads over. The layers
    // it reaches are required inside it — a weapon that reaches nothing could
    // never fire, and stating the rest without them says nothing.
    if let Some(attack) = optional::<Table>(table, "attack")? {
        let (targets, delivery, splash, slain) = parse_weapon(&attack, registry)?;
        def = def.with_attack_def(targets, delivery, splash, slain);
    }
    if let Some(turrets) = optional::<Vec<Table>>(table, "turrets")? {
        def = def.with_turrets(parse_turret_mounts(turrets, registry)?);
    }
    if let Some(fire) = optional::<String>(table, "turret_fire")? {
        def = def.with_turret_fire(content::turret_fire(&fire)?);
    }
    // A weapon may omit its acquisition range; the attack range is the default.
    // Read after the weapons, since whether there is one to arm is what decides it.
    if def.can_attack()
        && def.base_stat(EntityStatId::ACQUIRE_RANGE).is_none()
        && let Some(range) = def.base_stat(EntityStatId::ATTACK_RANGE)
    {
        def = def.with_stat(EntityStatId::ACQUIRE_RANGE, range);
    }
    if let Some(targetable) = optional::<u32>(table, "targetable")? {
        def = def.with_targetable(LayerMask::from(targetable));
    }
    if let Some(concealment) = optional::<String>(table, "concealment")? {
        def = def.with_concealment(content::concealment(&concealment)?);
    }
    if let Some(blocks_sight) = parse_blocks_sight(table)? {
        def = def.with_blocks_sight(blocks_sight);
    }
    if let Some(morphs) = optional::<Vec<Table>>(table, "morphs")? {
        def = def.with_morphs(parse_morphs(morphs, registry)?);
    }
    if let Some(sources) = optional::<Vec<Table>>(table, "field_sources")? {
        def = def.with_field_sources(parse_field_sources(&sources, registry)?);
    }
    if let Some(rules) = optional::<Vec<Table>>(table, "field_placement")? {
        def = def.with_field_placement(parse_field_placement(&rules, registry)?);
    }
    if let Some(effects) = optional::<Vec<Table>>(table, "field_effects")? {
        def = def.with_field_effects(parse_field_effects(&effects, registry)?);
    }
    if let Some(acts) = optional::<Vec<Table>>(table, "on_stand")? {
        def = def.with_standing_acts(parse_on_stand(&acts, registry)?);
    }
    if let Some(skills) = optional::<Vec<String>>(table, "skills")? {
        let ids = skills
            .iter()
            .map(|name| {
                registry.skill(name).ok_or_else(|| {
                    ScriptError::ContentError(format!("skill '{name}' is not defined"))
                })
            })
            .collect::<crate::Result<Vec<_>>>()?;
        def = def.with_skills(ids);
    }
    if let Some(passives) = optional::<Vec<String>>(table, "passives")? {
        let ids = passives
            .iter()
            .map(|name| {
                registry.entity_buff(name).ok_or_else(|| {
                    ScriptError::ContentError(format!("entity buff '{name}' is not defined"))
                })
            })
            .collect::<crate::Result<Vec<_>>>()?;
        def = def.with_passives(ids);
    }

    Ok(def)
}

/// Reads a repairer's `rate` block: `{ mode = ... }`, where the mode is
/// `"production"` or `"per_tick"` with a `health` amount.
///
/// Required, because the two pace the work so differently that inferring one would
/// hide the choice: a structure mended against its rise time and a casualty patched
/// up at a flat rate are both ordinary content.
fn parse_repair_rate(repairer: &Table) -> crate::Result<RepairRate> {
    let rate = required::<Table>(repairer, "rate")?;
    let mode = required::<String>(&rate, "mode")?;
    match mode.as_str() {
        "production" => Ok(RepairRate::Production),
        "per_tick" => {
            let health = required::<String>(&rate, "health")?;
            Ok(RepairRate::PerTick(content::fixed(&health)?))
        }
        other => Err(content::unexpected(
            "repair rate mode",
            &["'production'", "'per_tick'"],
            &content::quoted(other),
        )),
    }
}

/// Reads a repairer's `cost` block: `{ mode = ... }`, where the mode is `"free"`,
/// `"pro_rata"`, `"per_tick"` with a `resources` table of amounts, or `"energy"`
/// with a `per_health` rate.
///
/// Required, and `"free"` has to be said out loud: free work is a balance stance
/// rather than an absence, and inferring it would turn a misspelled field name into
/// unlimited free repair.
fn parse_repair_cost(repairer: &Table) -> crate::Result<RepairCost> {
    let cost = required::<Table>(repairer, "cost")?;
    let mode = required::<String>(&cost, "mode")?;
    match mode.as_str() {
        "free" => Ok(RepairCost::Free),
        "pro_rata" => Ok(RepairCost::ProRata),
        "per_tick" => {
            let resources = required::<Table>(&cost, "resources")?;
            Ok(RepairCost::PerTick(
                pairs::<u32>(&resources, "resources")?.into_iter().collect(),
            ))
        }
        "energy" => {
            let per_health = required::<String>(&cost, "per_health")?;
            Ok(RepairCost::Energy(content::fixed(&per_health)?))
        }
        other => Err(content::unexpected(
            "repair cost mode",
            &["'free'", "'pro_rata'", "'per_tick'", "'energy'"],
            &content::quoted(other),
        )),
    }
}

/// Reads one projectile: `{ speed, aim }` — a decimal string in cells per tick, and
/// whether the hit resolves against the target entity or the cell it was sent to.
fn parse_projectile(table: &Table) -> crate::Result<ProjectileDef> {
    let speed = required::<String>(table, "speed")?;
    let aim = required::<String>(table, "aim")?;
    Ok(ProjectileDef::new(
        content::fixed(&speed)?,
        content::attack_aim(&aim)?,
    ))
}

/// Reads where a summon sets its units down, which may be any aim:
/// `"caster"`, `"ground"`, `"fallen"`, one relation (`"own"`, `"ally"`,
/// `"enemy"`, `"neutral"`) or a list of relations on its own, or any but
/// `"caster"` as a `{ kind, only, range }` table — `kind` one of those names
/// or a list of relations, `only` the filter an aimed entity must pass,
/// `range` how close the caster must come (a cell count or a `{ stat = ... }`
/// table), each left out for none.
fn parse_summon_at(value: &Value, registry: &ContentRegistry) -> crate::Result<SummonAt> {
    let expected = [
        "an aim name",
        "a { kind = ..., only = ..., range = ... } table",
        "a list of relation names",
    ];
    let (kind, only, reach) = match value {
        Value::String(_) => (value.clone(), None, Reach::Wherever),
        Value::Table(aim) => match aim
            .raw_get::<Value>("kind")
            .map_err(|error| field_error("kind", error))?
        {
            // A table naming no kind lists relations.
            Value::Nil => {
                match list_shape(aim, "aim")? {
                    ListShape::Keyed => {
                        return Err(content::unexpected(
                            "aim",
                            &expected,
                            "a keyed table naming no kind",
                        ));
                    }
                    ListShape::Whole | ListShape::Gapped => {}
                }
                return Ok(SummonAt::Standing {
                    whom: Whom {
                        relations: parse_relations(value, "aim")?,
                        kinds: Kinds::Any,
                    },
                    reach: Reach::Wherever,
                });
            }
            kind => (
                kind,
                optional::<Value>(aim, "only")?,
                parse_reach(aim, registry)?,
            ),
        },
        other => {
            return Err(content::unexpected("aim", &expected, &found(other)));
        }
    };
    let filter = |only: Option<Value>| match only {
        Some(only) => parse_kinds(&only, "aim filter"),
        None => Ok(Kinds::Any),
    };
    let kind = match &kind {
        Value::String(name) => name.to_string_lossy(),
        Value::Table(_) => {
            return Ok(SummonAt::Standing {
                whom: Whom {
                    relations: parse_relations(&kind, "aim kind")?,
                    kinds: filter(only)?,
                },
                reach,
            });
        }
        other => {
            return Err(content::unexpected(
                "aim kind",
                &["an aim name", "a list of relation names"],
                &found(other),
            ));
        }
    };
    match kind.as_str() {
        "caster" => match (only, value) {
            (None, Value::String(_)) => Ok(SummonAt::Caster),
            _ => Err(ScriptError::ContentError(
                "a caster aim is written \"caster\": it takes no filter and no range".to_string(),
            )),
        },
        "ground" => match only {
            None => Ok(SummonAt::Ground { reach }),
            Some(_) => Err(ScriptError::ContentError(
                "a ground aim takes no filter".to_string(),
            )),
        },
        "fallen" => Ok(SummonAt::Fallen {
            kinds: filter(only)?,
            reach,
        }),
        // Anything else names whose it must be, in the same words every other
        // capability uses.
        whose => {
            let relations = content::relation(whose).map(Relations::from).map_err(|_| {
                unexpected_aim(
                    "aim",
                    &["'caster'", "'ground'", "'fallen'"],
                    &content::quoted(whose),
                )
            })?;
            Ok(SummonAt::Standing {
                whom: Whom {
                    relations,
                    kinds: filter(only)?,
                },
                reach,
            })
        }
    }
}

/// Reads the entity a cast acts on: `"caster"`, or something standing.
fn parse_recipient(value: &Value, registry: &ContentRegistry) -> crate::Result<Recipient> {
    match parse_summon_at(value, registry)? {
        SummonAt::Caster => Ok(Recipient::Caster),
        SummonAt::Standing { whom, reach } => Ok(Recipient::Standing { whom, reach }),
        SummonAt::Ground { .. } => Err(unexpected_aim("recipient", &["'caster'"], "'ground'")),
        SummonAt::Fallen { .. } => Err(unexpected_aim("recipient", &["'caster'"], "'fallen'")),
    }
}

/// Reads the spot a cast acts around: `"caster"`, the ground, or something
/// standing.
fn parse_spot(value: &Value, registry: &ContentRegistry) -> crate::Result<Spot> {
    match parse_summon_at(value, registry)? {
        SummonAt::Caster => Ok(Spot::Caster),
        SummonAt::Ground { reach } => Ok(Spot::Ground { reach }),
        SummonAt::Standing { whom, reach } => Ok(Spot::Standing { whom, reach }),
        SummonAt::Fallen { .. } => Err(unexpected_aim(
            "spot",
            &["'caster'", "'ground'"],
            "'fallen'",
        )),
    }
}

/// Reads an aim away from the caster: the ground, or something standing.
fn parse_away(value: &Value, registry: &ContentRegistry) -> crate::Result<Away> {
    let what = "aim away from the caster";
    match parse_summon_at(value, registry)? {
        SummonAt::Ground { reach } => Ok(Away::Ground { reach }),
        SummonAt::Standing { whom, reach } => Ok(Away::Standing { whom, reach }),
        SummonAt::Caster => Err(unexpected_aim(what, &["'ground'"], "'caster'")),
        SummonAt::Fallen { .. } => Err(unexpected_aim(what, &["'ground'"], "'fallen'")),
    }
}

/// Reads an aim at something standing.
fn parse_standing_aim(value: &Value, registry: &ContentRegistry) -> crate::Result<(Whom, Reach)> {
    let what = "aim at something standing";
    match parse_summon_at(value, registry)? {
        SummonAt::Standing { whom, reach } => Ok((whom, reach)),
        SummonAt::Caster => Err(unexpected_aim(what, &[], "'caster'")),
        SummonAt::Ground { .. } => Err(unexpected_aim(what, &[], "'ground'")),
        SummonAt::Fallen { .. } => Err(unexpected_aim(what, &[], "'fallen'")),
    }
}

/// The error for an aim `what` that found `found` where it takes one of
/// `aims`, a relation name, or a list of relation names.
fn unexpected_aim(what: &str, aims: &[&str], found: &str) -> ScriptError {
    let relations: Vec<String> = content::relation_names(Relations::EVERY)
        .into_iter()
        .map(content::quoted)
        .collect();
    let mut expected = aims.to_vec();
    expected.extend(relations.iter().map(String::as_str));
    expected.push("a list of relation names");
    content::unexpected(what, &expected, found)
}

/// Reads a filter: `{ types = {...}, tags = {...} }`, or `"any"` for one that
/// names everything. Which vocabulary each name is drawn from is said rather
/// than guessed, since a type and a tag may share a name.
fn parse_kinds(value: &Value, what: &str) -> crate::Result<Kinds> {
    match value {
        Value::String(any) if any == "any" => Ok(Kinds::Any),
        Value::Table(kinds) => {
            let mut named: Vec<Kind> = Vec::new();
            for name in optional::<Vec<String>>(kinds, "types")?.unwrap_or_default() {
                named.push(Kind::Type(name));
            }
            for name in optional::<Vec<String>>(kinds, "tags")?.unwrap_or_default() {
                named.push(Kind::Tag(name));
            }
            Ok(Kinds::only(named))
        }
        other => Err(content::unexpected(
            what,
            &["'any'", "a { types = {...}, tags = {...} } table"],
            &found(other),
        )),
    }
}

/// Reads what a death hands on: each entry names the entity type left standing,
/// how many of it (one unless said), and the deaths that leave it — the
/// engine's own rule unless the entry names them itself.
fn parse_leaves(dying: &Table) -> crate::Result<Vec<Bequest>> {
    let Some(leaves) = optional::<Vec<Table>>(dying, "leaves")? else {
        return Ok(Vec::new());
    };
    let mut bequests = Vec::with_capacity(leaves.len());
    for entry in leaves {
        let entity_type = required::<String>(&entry, "entity")?;
        let count = optional::<u32>(&entry, "count")?.unwrap_or(1);
        let causes = match optional::<Vec<String>>(&entry, "on")? {
            None => LeftBy::Ordinary,
            Some(names) => LeftBy::Named(
                names
                    .iter()
                    .map(|name| content::death_kind(name))
                    .collect::<crate::Result<Vec<_>>>()?,
            ),
        };
        bequests.push(Bequest::new(&entity_type, count, causes));
    }
    Ok(bequests)
}

/// Reads the weapon a block states: what it reaches, how its hit travels, what
/// that hit spreads over, and what it leaves of what it kills. Shared by the
/// body's own weapon and every turret's.
fn parse_weapon(
    table: &Table,
    registry: &ContentRegistry,
) -> crate::Result<(LayerMask, Delivery, Option<SplashDef>, Slain)> {
    let targets = required::<u32>(table, "targets")?;
    let delivery = match optional::<String>(table, "projectile")? {
        None => Delivery::Instant,
        Some(projectile) => {
            let id = registry.projectile(&projectile).ok_or_else(|| {
                ScriptError::ContentError(format!("projectile '{projectile}' is not defined"))
            })?;
            Delivery::Projectile(id)
        }
    };
    let splash = match optional::<Table>(table, "splash")? {
        None => None,
        Some(splash) => {
            let shape = required::<String>(&splash, "shape")?;
            let shape = content::splash_shape(&shape)?;
            let core = required::<Table>(&splash, "core")?;
            let core = (
                parse_area(
                    "splash core area",
                    &required::<Value>(&core, "area")?,
                    registry,
                )?,
                content::fixed(&required::<String>(&core, "fraction")?)?,
            );
            let rings = splash_rings(&splash, registry)?;
            let layers = required::<u32>(&splash, "layers")?;
            let friendly_fire = required_flag(&splash, "friendly_fire")?;
            Some(SplashDef::new(
                shape,
                core,
                rings,
                LayerMask::from(layers),
                friendly_fire,
            ))
        }
    };
    let slain = match optional::<String>(table, "slain")? {
        None => Slain::Remains,
        Some(slain) => content::slain(&slain)?,
    };
    Ok((LayerMask::from(targets), delivery, splash, slain))
}

/// Reads one turret: the weapon it fires, which of the mounting type's stats each
/// of its numbers reads, and whether it works a target while the body walks.
fn parse_turret(table: &Table, registry: &ContentRegistry) -> crate::Result<TurretDef> {
    let (targets, delivery, splash, slain) = parse_weapon(table, registry)?;
    let conduct = match optional::<String>(table, "conduct")? {
        None => WeaponConduct::Halts,
        Some(conduct) => content::weapon_conduct(&conduct)?,
    };
    let mut stats = TurretStats::default();
    if let Some(named) = optional::<Table>(table, "stats")? {
        for (field, slot) in [
            ("damage", &mut stats.damage),
            ("range", &mut stats.range),
            ("acquire_range", &mut stats.acquire_range),
            ("period", &mut stats.period),
            ("damage_point", &mut stats.damage_point),
            ("aim_rate", &mut stats.aim_rate),
            ("arc", &mut stats.arc),
        ] {
            let Some(name) = optional::<String>(&named, field)? else {
                continue;
            };
            *slot = registry.entity_stat(&name).ok_or_else(|| {
                ScriptError::ContentError(format!("stat '{name}' is not defined"))
            })?;
        }
    }
    Ok(TurretDef::new(
        Weapon::new(targets, delivery, splash, slain),
        stats,
        conduct,
    ))
}

/// Reads a type's turret mounts: which gun each is, and the patch of the
/// footprint it sits on — `at` from the footprint's own origin, `size` in cells.
fn parse_turret_mounts(
    mounts: Vec<Table>,
    registry: &ContentRegistry,
) -> crate::Result<Vec<TurretMount>> {
    let mut out = Vec::with_capacity(mounts.len());
    for mount in mounts {
        let name = required::<String>(&mount, "turret")?;
        let turret = registry
            .turret(&name)
            .ok_or_else(|| ScriptError::ContentError(format!("turret '{name}' is not defined")))?;
        let at = optional::<Table>(&mount, "at")?;
        let origin = match at {
            None => CellPos::new(0, 0),
            Some(at) => CellPos::new(
                at.get::<u32>(1)
                    .map_err(|error| field_error("turret mount x", error))?,
                at.get::<u32>(2)
                    .map_err(|error| field_error("turret mount y", error))?,
            ),
        };
        let size = match optional::<Table>(&mount, "size")? {
            None => CellSize::ONE,
            Some(size) => CellSize::new(
                size.get::<u32>(1)
                    .map_err(|error| field_error("turret mount width", error))?,
                size.get::<u32>(2)
                    .map_err(|error| field_error("turret mount height", error))?,
            ),
        };
        out.push(TurretMount::new(turret, origin, size));
    }
    Ok(out)
}

/// Reads a splash `rings` list: an array of `{ width, fraction }` tables,
/// innermost first, where the width is a number of cells as
/// [`parse_quantity`] reads one and the fraction a decimal string.
fn splash_rings(
    splash: &Table,
    registry: &ContentRegistry,
) -> crate::Result<Vec<(Quantity, FixedU64)>> {
    let rings: Vec<Table> = required(splash, "rings")?;
    rings
        .iter()
        .map(|ring| {
            Ok((
                parse_quantity(
                    "splash ring width",
                    "cell",
                    &required::<Value>(ring, "width")?,
                    registry,
                )?,
                content::fixed(&required::<String>(ring, "fraction")?)?,
            ))
        })
        .collect()
}

/// Reads the `stats = { name = value }` table: each key is a registered stat
/// name (built-in, or content-declared with `define_entity_stat`), each value a
/// non-negative integer or a decimal string. An unknown name is rejected — a
/// custom stat must be declared before it is set.
fn parse_stats(
    stats: &Table,
    registry: &ContentRegistry,
) -> crate::Result<Vec<(EntityStatId, FixedU64)>> {
    let mut out = Vec::new();
    for pair in stats.pairs::<String, Value>() {
        let (name, value) = pair.map_err(|error| field_error("stats", error))?;
        let stat = registry
            .entity_stat(&name)
            .ok_or_else(|| ScriptError::ContentError(format!("stat '{name}' is not defined")))?;
        out.push((stat, stat_value(&name, value)?));
    }
    Ok(out)
}

/// Reads the `pools = { name = { maximum = ..., regen? = ..., drain? = ...,
/// initial? = ... } }` table: each key is a registered pool's name, each
/// value its maximum and rates, an unnamed rate at zero, and where it starts
/// (see [`parse_initial`]; unsaid, full). An unknown name is rejected.
fn parse_pools(pools: &Table, registry: &ContentRegistry) -> crate::Result<Vec<Pool>> {
    let mut out = Vec::new();
    for pair in pools.pairs::<String, Table>() {
        let (name, declaration) = pair.map_err(|error| field_error("pools", error))?;
        let pool = registry
            .pool(&name)
            .ok_or_else(|| ScriptError::ContentError(format!("pool '{name}' is not defined")))?;
        let rate = |key: &str| -> crate::Result<FixedU64> {
            match optional::<Value>(&declaration, key)? {
                Some(value) => fixed_value(&format!("pool '{name}' {key}"), &value),
                None => Ok(FixedU64::ZERO),
            }
        };
        let initial = match optional::<Value>(&declaration, "initial")? {
            Some(value) => parse_initial(&format!("pool '{name}' initial"), &value)?,
            None => PoolInitial::Full,
        };
        out.push(Pool::new(
            pool,
            *registry.pool_def(pool),
            fixed_value(
                &format!("pool '{name}' maximum"),
                &required::<Value>(&declaration, "maximum")?,
            )?,
            rate("regen")?,
            rate("drain")?,
            initial,
        ));
    }
    Ok(out)
}

/// Reads `rise = { time = ..., pools = { name = held } }`: the ticks of
/// work rising takes, and how a rising entity holds each named pool —
/// `"initial"`, `"gained_on_risen"`, or `{ follows_work_from = ... }` for a
/// pool following the work (see [`parse_rise_pool_initial`]). An unknown pool
/// name is rejected.
fn parse_rise(
    rise: &Table,
    registry: &ContentRegistry,
) -> crate::Result<(u32, Vec<(PoolId, RisePool)>)> {
    let mut pools = Vec::new();
    for pair in required::<Table>(rise, "pools")?.pairs::<String, Value>() {
        let (name, value) = pair.map_err(|error| field_error("rise pools", error))?;
        let pool = registry
            .pool(&name)
            .ok_or_else(|| ScriptError::ContentError(format!("pool '{name}' is not defined")))?;
        let holding = keyword_or_table(
            &format!("rise pool '{name}'"),
            &value,
            &[
                ("initial", RisePool::Initial),
                ("gained_on_risen", RisePool::GainedOnRisen),
            ],
            &["a { follows_work_from = ... } table"],
            |table| {
                Ok(RisePool::FollowsWork(parse_rise_pool_initial(
                    &format!("rise pool '{name}' follows_work_from"),
                    &required::<Value>(table, "follows_work_from")?,
                )?))
            },
        )?;
        pools.push((pool, holding));
    }
    Ok((required::<u32>(rise, "time")?, pools))
}

/// Reads where a pool following the work starts: `{ share = "0.1" }`, or an
/// amount — a non-negative integer or a decimal string.
fn parse_rise_pool_initial(what: &str, value: &Value) -> crate::Result<RisePoolInitial> {
    match value {
        Value::Table(table) => Ok(RisePoolInitial::Share(fixed_value(
            &format!("{what} share"),
            &required::<Value>(table, "share")?,
        )?)),
        other => Ok(RisePoolInitial::Amount(fixed_value(what, other)?)),
    }
}

/// Reads where a pool starts: `"full"`, `{ share = "0.25" }`, or an amount —
/// a non-negative integer or a decimal string.
fn parse_initial(what: &str, value: &Value) -> crate::Result<PoolInitial> {
    match value {
        Value::String(text) if text.to_string_lossy() == "full" => Ok(PoolInitial::Full),
        Value::Table(table) => Ok(PoolInitial::Share(fixed_value(
            &format!("{what} share"),
            &required::<Value>(table, "share")?,
        )?)),
        other => Ok(PoolInitial::Amount(fixed_value(what, other)?)),
    }
}

/// Reads one stat value: a non-negative integer, or a decimal string for a
/// fractional value (floats are rejected at the determinism boundary).
fn stat_value(name: &str, value: Value) -> crate::Result<FixedU64> {
    fixed_value(&format!("stat '{name}'"), &value)
}

/// Reads `location.size`: an integer `n` means an `n×n` footprint; a `{w, h}`
/// array gives the two dimensions.
fn cell_size(location: &Table) -> crate::Result<CellSize> {
    match required::<Value>(location, "size")? {
        Value::Integer(side) => {
            let side = dimension(side)?;
            Ok(CellSize::new(side, side))
        }
        Value::Table(size) => {
            let width = index(&size, 1)?;
            let height = index(&size, 2)?;
            Ok(CellSize::new(width, height))
        }
        other => Err(ScriptError::ContentError(format!(
            "size must be an integer or {{width, height}}, got {}",
            other.type_name()
        ))),
    }
}

/// Reads a `{kind = amount}` map as `(kind, amount)` pairs.
fn pairs<V: mlua::FromLua>(table: &Table, field: &str) -> crate::Result<Vec<(String, V)>> {
    let mut entries = Vec::new();
    for pair in table.clone().pairs::<String, V>() {
        entries.push(pair.map_err(|error| field_error(field, error))?);
    }
    Ok(entries)
}

/// Reads a `resource_carrier` map: each kind maps to `{capacity, time,
/// presence, drain, banking, sources}`. `drain` defaults to the capacity,
/// `banking` to `carried`, and `sources` to any source of the kind.
fn harvest_kinds(carrier: &Table) -> crate::Result<Vec<(String, HarvestData)>> {
    let mut carries = Vec::new();
    for pair in carrier.clone().pairs::<String, Table>() {
        let (kind, data) = pair.map_err(|error| field_error("resource_carrier", error))?;
        let capacity = required::<u32>(&data, "capacity")?;
        let banking = match optional::<String>(&data, "banking")? {
            Some(name) => content::banking(&name)?,
            None => Banking::Carried,
        };
        let harvest = HarvestData::new(
            capacity,
            optional::<u32>(&data, "drain")?.unwrap_or(capacity),
            required::<u32>(&data, "time")?,
            work_presence(&required::<Value>(&data, "presence")?)?,
            banking,
            match optional::<Value>(&data, "sources")? {
                Some(sources) => parse_kinds(&sources, "harvest sources")?,
                None => Kinds::Any,
            },
        );
        carries.push((kind, harvest));
    }
    Ok(carries)
}

/// Reads a `berths` map: each group name maps to `{ points, slots }` — the
/// `{x, y}` points about the footprint, in cells from its anchor as whole
/// numbers or decimal strings of either sign, and how many workers sit at
/// once, defaulting to one per point.
fn berth_groups(berths: &Table) -> crate::Result<Vec<(String, BerthGroup)>> {
    let mut groups = Vec::new();
    for (name, group) in pairs::<Table>(berths, "berths")? {
        let points = required::<Vec<Vec<Value>>>(&group, "points")?
            .into_iter()
            .map(|point| match point.as_slice() {
                [x, y] => Ok(FixedVec2::new(
                    signed_fixed_value("berth x", x)?,
                    signed_fixed_value("berth y", y)?,
                )),
                _ => Err(ScriptError::ContentError(format!(
                    "berth group '{name}' points must be {{x, y}} pairs"
                ))),
            })
            .collect::<crate::Result<Vec<_>>>()?;
        let slots = optional::<usize>(&group, "slots")?.unwrap_or(points.len());
        groups.push((name, BerthGroup::new(points, slots)));
    }
    Ok(groups)
}

/// Reads a fixed-point value of either sign: a whole number, or a decimal
/// string (floats are rejected at the determinism boundary).
fn signed_fixed_value(what: &str, value: &Value) -> crate::Result<FixedI64> {
    match value {
        Value::Integer(n) => Ok(FixedI64::from_num(*n)),
        Value::String(s) => content::signed_fixed(&s.to_string_lossy()),
        other => Err(ScriptError::ContentError(format!(
            "{what} must be an integer or a decimal string, got {}",
            other.type_name()
        ))),
    }
}

/// Reads a non-negative fixed-point value: a whole number, or a decimal string
/// (floats are rejected at the determinism boundary).
fn fixed_value(what: &str, value: &Value) -> crate::Result<FixedU64> {
    match value {
        Value::Integer(n) if *n >= 0 => Ok(FixedU64::from_num(*n)),
        Value::String(s) => content::fixed(&s.to_string_lossy()),
        other => Err(ScriptError::ContentError(format!(
            "{what} must be a non-negative integer or a decimal string, got {}",
            other.type_name()
        ))),
    }
}

/// Reads a setting written either as one of `options`' keywords or as a table
/// `read` converts, naming both forms when it is neither.
fn keyword_or_table<T: Clone>(
    what: &str,
    value: &Value,
    options: &[(&str, T)],
    tables: &[&str],
    read: impl FnOnce(&Table) -> crate::Result<T>,
) -> crate::Result<T> {
    match value {
        Value::Table(table) => read(table),
        Value::String(name) => {
            let name = name.to_string_lossy();
            options
                .iter()
                .find(|(keyword, _)| *keyword == name)
                .map(|(_, option)| option.clone())
                .ok_or_else(|| {
                    keyword_or_table_error(what, options, tables, &content::quoted(&name))
                })
        }
        other => Err(keyword_or_table_error(what, options, tables, &found(other))),
    }
}

/// The error for a value that is neither a keyword of `options` nor one of the
/// `tables` forms.
fn keyword_or_table_error<T>(
    what: &str,
    options: &[(&str, T)],
    tables: &[&str],
    found: &str,
) -> ScriptError {
    let keywords: Vec<String> = options
        .iter()
        .map(|(name, _)| content::quoted(name))
        .collect();
    let mut expected: Vec<&str> = keywords.iter().map(String::as_str).collect();
    expected.extend_from_slice(tables);
    content::unexpected(what, &expected, found)
}

/// Reads a work presence: `{ hidden = { crew } }` or `{ present = { crew } }`
/// for one that stands or hides on its own, `{ attached = { berths, stance } }`
/// for one that sits in a job's berths.
fn work_presence(value: &Value) -> crate::Result<WorkPresence> {
    match value {
        Value::Table(table) => work_presence_table(table),
        other => Err(content::unexpected(
            "work presence",
            &[
                "a { hidden = ... } table",
                "a { present = ... } table",
                "an { attached = ... } table",
            ],
            &found(other),
        )),
    }
}

/// Reads the table form of a presence: exactly one of `hidden`, `present` or
/// `attached`.
fn work_presence_table(table: &Table) -> crate::Result<WorkPresence> {
    let hidden = optional::<Table>(table, "hidden")?;
    let present = optional::<Table>(table, "present")?;
    let attached = optional::<Table>(table, "attached")?;
    match (hidden, present, attached) {
        (Some(hidden), None, None) => Ok(WorkPresence::Hidden {
            crew: crew_limit(&hidden)?,
        }),
        (None, Some(present), None) => Ok(WorkPresence::Present {
            crew: crew_limit(&present)?,
        }),
        (None, None, Some(attached)) => Ok(WorkPresence::Attached(attachment(&attached)?)),
        _ => Err(ScriptError::ContentError(
            "a work presence table must have exactly one of 'hidden', 'present' or 'attached'"
                .to_string(),
        )),
    }
}

/// Reads the `crew` of a presence: how many workers may work one job at once,
/// as a count or `"any"`.
fn crew_limit(table: &Table) -> crate::Result<CrewLimit> {
    match required::<Value>(table, "crew")? {
        Value::String(any) if any == "any" => Ok(CrewLimit::Unlimited),
        Value::Integer(at_once) if at_once >= 0 => Ok(CrewLimit::limit(at_once as usize)),
        other => Err(content::unexpected(
            "crew limit",
            &["a count", &content::quoted("any")],
            &found(&other),
        )),
    }
}

/// Reads the berth group name and the stance of an `attached` presence.
fn attachment(attached: &Table) -> crate::Result<Attachment> {
    let berths = required::<String>(attached, "berths")?;
    let stance = berth_stance(&required::<Value>(attached, "stance")?)?;
    Ok(Attachment::new(berths, stance))
}

/// Reads an orphan fate: the keyword `"perish"` or `"linger"`, or a
/// `{ linger = ... }` table saying how the broodlings linger.
fn orphan_fate(value: &Value) -> crate::Result<OrphanFate> {
    keyword_or_table(
        "orphan fate",
        value,
        &[
            ("perish", OrphanFate::Perish),
            ("linger", OrphanFate::Linger(Lingering::Stay)),
        ],
        &["a { linger = { reseat = { distance = ... } } } table"],
        |table| {
            Ok(OrphanFate::Linger(lingering(&required::<Table>(
                table, "linger",
            )?)?))
        },
    )
}

/// Reads how set-down broodlings linger from a `{ reseat = { distance = ... } }`
/// table.
fn lingering(table: &Table) -> crate::Result<Lingering> {
    let reseat = required::<Table>(table, "reseat")?;
    Ok(Lingering::Reseat {
        distance: required::<u32>(&reseat, "distance")?,
    })
}

/// Reads a berth stance: `"still"`, `{ circling = { speed, dwell } }`,
/// `{ roaming = { speed, dwell } }`, or `{ orbit = { radius, period } }`.
fn berth_stance(value: &Value) -> crate::Result<BerthStance> {
    keyword_or_table(
        "berth stance",
        value,
        &[("still", BerthStance::Still)],
        &[
            "a { circling = ... } table",
            "a { roaming = ... } table",
            "an { orbit = ... } table",
        ],
        moving_berth_stance,
    )
}

/// Reads the table of a stance that keeps a worker on the move: exactly one of
/// `circling`, `roaming` or `orbit`.
fn moving_berth_stance(table: &Table) -> crate::Result<BerthStance> {
    let circling = optional::<Table>(table, "circling")?;
    let roaming = optional::<Table>(table, "roaming")?;
    let orbit = optional::<Table>(table, "orbit")?;
    match (circling, roaming, orbit) {
        (Some(circling), None, None) => {
            let (speed, dwell) = berth_hopping(&circling)?;
            Ok(BerthStance::Circling { speed, dwell })
        }
        (None, Some(roaming), None) => {
            let (speed, dwell) = berth_hopping(&roaming)?;
            Ok(BerthStance::Roaming { speed, dwell })
        }
        (None, None, Some(orbit)) => Ok(BerthStance::Orbit {
            radius: fixed_value("orbit radius", &required::<Value>(&orbit, "radius")?)?,
            period: required::<u32>(&orbit, "period")?,
        }),
        _ => Err(ScriptError::ContentError(
            "a berth stance table must have exactly one of 'circling', 'roaming' or 'orbit'"
                .to_string(),
        )),
    }
}

/// Reads the `speed` and `dwell` of a stance that moves between berths.
fn berth_hopping(table: &Table) -> crate::Result<(FixedU64, u32)> {
    Ok((
        fixed_value("berth-to-berth speed", &required::<Value>(table, "speed")?)?,
        required::<u32>(table, "dwell")?,
    ))
}

/// Reads a builder attendance: a keyword for one with no presence of its own,
/// or the table form of a [`work_presence`] for one that declares where it
/// stands.
fn builder_attendance(value: &Value) -> crate::Result<BuilderAttendance> {
    keyword_or_table(
        "builder attendance",
        value,
        &[
            ("unattended", BuilderAttendance::Unattended),
            ("consumed", BuilderAttendance::Consumed),
        ],
        &[
            "a { hidden = ... } table",
            "a { present = ... } table",
            "an { attached = ... } table",
        ],
        |table| Ok(BuilderAttendance::Crew(work_presence_table(table)?)),
    )
}

/// A required table field.
fn required<T: mlua::FromLua>(table: &Table, field: &str) -> crate::Result<T> {
    let value: T = table
        .get(field)
        .map_err(|error| field_error(field, error))?;
    Ok(value)
}

/// An optional table field, `None` when absent.
fn optional<T: mlua::FromLua>(table: &Table, field: &str) -> crate::Result<Option<T>> {
    let value: Option<T> = table
        .get(field)
        .map_err(|error| field_error(field, error))?;
    Ok(value)
}

/// A required "whose" field (see [`parse_relations`]).
fn required_relations(table: &Table, field: &str) -> crate::Result<Relations> {
    parse_relations(&required::<Value>(table, field)?, field)
}

/// Reads a "whose": one relation's name (`"enemy"`) or a list of them
/// (`{ "own", "ally" }`), naming the set of those relations.
fn parse_relations(value: &Value, what: &str) -> crate::Result<Relations> {
    let expected = ["a relation name", "a list of relation names"];
    match value {
        Value::String(name) => content::relation(&name.to_string_lossy()).map(Relations::from),
        Value::Table(names) if names.metatable().is_some() => Err(content::unexpected(
            what,
            &expected,
            "a table with a metatable",
        )),
        Value::Table(names) => match list_shape(names, what)? {
            ListShape::Keyed => Err(content::unexpected(what, &expected, "a keyed table")),
            ListShape::Gapped => Err(content::unexpected(
                what,
                &expected,
                "a list not numbered 1, 2, ... without a gap",
            )),
            ListShape::Whole => {
                let names = names
                    .sequence_values::<String>()
                    .collect::<mlua::Result<Vec<String>>>()
                    .map_err(|error| field_error(what, error))?;
                content::relations(&names)
            }
        },
        other => Err(content::unexpected(what, &expected, &found(other))),
    }
}

/// How a table's entries stand as a list.
enum ListShape {
    /// Entries under 1, 2, … with none missing.
    Whole,
    /// Only numbered entries, not numbered 1, 2, … without a gap.
    Gapped,
    /// An entry under a key that is not a number.
    Keyed,
}

/// The shape of `table`'s entries as a list.
fn list_shape(table: &Table, what: &str) -> crate::Result<ListShape> {
    let mut entries = 0;
    for pair in table.pairs::<Value, Value>() {
        let (key, _) = pair.map_err(|error| field_error(what, error))?;
        match key {
            Value::Integer(_) => entries += 1,
            _ => return Ok(ListShape::Keyed),
        }
    }
    let listed = table.sequence_values::<Value>().count();
    if listed == entries {
        Ok(ListShape::Whole)
    } else {
        Ok(ListShape::Gapped)
    }
}

/// A required boolean field.
///
/// Read through `Option` rather than as a plain `bool`, because Lua's `nil`
/// converts to `false` — a direct read cannot tell an absent flag from one that
/// was deliberately set to `false`.
fn required_flag(table: &Table, field: &str) -> crate::Result<bool> {
    optional::<bool>(table, field)?
        .ok_or_else(|| ScriptError::ContentError(format!("field '{field}' is required")))
}

/// A required positional (array) element.
fn index(table: &Table, position: i64) -> crate::Result<u32> {
    let value: i64 = table
        .get(position)
        .map_err(|error| ScriptError::ContentError(format!("element {position}: {error}")))?;
    dimension(value)
}

/// Narrows a Lua integer to a `u32` footprint dimension.
fn dimension(value: i64) -> crate::Result<u32> {
    u32::try_from(value)
        .map_err(|_| ScriptError::ContentError(format!("size {value} out of range")))
}

fn field_error(field: &str, error: mlua::Error) -> ScriptError {
    ScriptError::ContentError(format!("field '{field}': {error}"))
}

/// Reads one skill: `{ caster, cooldown, ... }` — the `caster` arm decides the
/// remaining fields. An entity cast reads `{ cost?, cast?, effect }`, its aim
/// said inside the effect; a player cast reads `{ price?, effect }` and takes
/// no target (the cast lands on the casting player). A missing `cost` block (a
/// player cast's `price`) is a free skill.
fn parse_skill(table: &Table, registry: &ContentRegistry) -> crate::Result<SkillDef> {
    let cooldown = required::<u32>(table, "cooldown")?;
    let caster = match required::<String>(table, "caster")?.as_str() {
        "entity"
            if optional::<Value>(table, "target")?.is_some()
                || optional::<Value>(table, "range")?.is_some() =>
        {
            return Err(ScriptError::ContentError(
                "an entity skill says its aim and range inside its effect, not beside it"
                    .to_string(),
            ));
        }
        "entity" => SkillCaster::Entity {
            costs: match optional::<Table>(table, "cost")? {
                Some(cost) => parse_costs(&cost)?,
                None => Vec::new(),
            },
            casting: parse_casting(table, registry)?,
            effect: parse_entity_effect(&required::<Table>(table, "effect")?, registry)?,
        },
        "player" => {
            if optional::<Value>(table, "target")?.is_some() {
                return Err(ScriptError::ContentError(
                    "a player-cast skill takes no target: the cast lands on the casting player"
                        .to_string(),
                ));
            }
            SkillCaster::Player {
                price: match optional::<Table>(table, "price")? {
                    Some(price) => pairs::<u32>(&price, "price")?.into_iter().collect(),
                    None => Price::new(),
                },
                effect: parse_player_effect(&required::<Table>(table, "effect")?, registry)?,
            }
        }
        other => {
            return Err(content::unexpected(
                "skill caster",
                &["'entity'", "'player'"],
                &content::quoted(other),
            ));
        }
    };
    let requires = parse_requires(table, registry)?;
    Ok(SkillDef {
        cooldown,
        caster,
        requires,
    })
}

/// Reads a research definition: a `price` table of resource amounts, the
/// research `time` in ticks, an optional player `buff` applied on completion,
/// and optional `requires` entries. The buff name resolves in the player-buff
/// registry.
fn parse_research(table: &Table, registry: &ContentRegistry) -> crate::Result<ResearchDef> {
    let price: Price = match optional::<Table>(table, "price")? {
        Some(price) => pairs::<u32>(&price, "price")?.into_iter().collect(),
        None => Price::new(),
    };
    let time = required::<u32>(table, "time")?;
    let buff = match optional::<String>(table, "buff")? {
        Some(name) => Some(registry.player_buff(&name).ok_or_else(|| {
            ScriptError::ContentError(format!("player buff '{name}' is not defined"))
        })?),
        None => None,
    };
    let requires = parse_requires(table, registry)?;
    Ok(ResearchDef::new(price, time, buff, requires))
}

/// Reads a `cost` block — a skill's, a change of form's or an upkeep's: any of
/// `resources` (a table of amounts), `energy`, and `health` (decimal strings),
/// each present entry one cost the entity pays.
fn parse_costs(cost: &Table) -> crate::Result<Vec<Cost>> {
    let mut costs = Vec::new();
    if let Some(resources) = optional::<Table>(cost, "resources")? {
        costs.push(Cost::Resources(
            pairs::<u32>(&resources, "resources")?.into_iter().collect(),
        ));
    }
    if let Some(energy) = optional::<String>(cost, "energy")? {
        costs.push(Cost::Energy(content::fixed(&energy)?));
    }
    if let Some(health) = optional::<String>(cost, "health")? {
        costs.push(Cost::Health(content::fixed(&health)?));
    }
    if costs.is_empty() {
        return Err(ScriptError::ContentError(
            "skill cost must name at least one of resources, energy, or health".to_string(),
        ));
    }
    Ok(costs)
}

/// Reads which plane an entity occupies: `"static"`, or `{ claim = ... }`
/// with how the body is met there (see [`parse_outline`]).
fn parse_occupancy(value: &Value) -> crate::Result<Occupancy> {
    let expected = ["'static'", "a { claim = ... } table"];
    match value {
        Value::String(word) => match word.to_string_lossy().as_str() {
            "static" => Ok(Occupancy::Static),
            other => Err(content::unexpected(
                "occupancy",
                &expected,
                &content::quoted(other),
            )),
        },
        Value::Table(occupancy) => Ok(Occupancy::Claim(parse_outline(&required::<Value>(
            occupancy, "claim",
        )?)?)),
        other => Err(content::unexpected("occupancy", &expected, &found(other))),
    }
}

/// Reads how a body on the claim plane is met: `"cells"`, or
/// `{ radius = ... }` for a circle, the radius a decimal string or a whole
/// number of cells.
fn parse_outline(value: &Value) -> crate::Result<Outline> {
    let expected = ["'cells'", "a { radius = ... } table"];
    match value {
        Value::String(word) => match word.to_string_lossy().as_str() {
            "cells" => Ok(Outline::Cells),
            other => Err(content::unexpected(
                "claim",
                &expected,
                &content::quoted(other),
            )),
        },
        Value::Table(circle) => Ok(Outline::Circle {
            radius: fixed_value("radius", &required::<Value>(circle, "radius")?)?,
        }),
        other => Err(content::unexpected("claim", &expected, &found(other))),
    }
}

/// Reads a mover's `{ precedence, jostles }`: how high its body ranks —
/// `"absolute"`, or a number as [`parse_quantity`] reads one — and whose
/// bodies it may move at all.
fn parse_movement(table: &Table, registry: &ContentRegistry) -> crate::Result<MovementDef> {
    let forms = [
        "'absolute'",
        "a precedence count",
        "a decimal string",
        "a { stat = ... } table",
    ];
    let value = required::<Value>(table, "precedence")?;
    let precedence = match &value {
        Value::String(keyword) if keyword == "absolute" => Precedence::Absolute,
        Value::String(decimal) => match content::fixed(&decimal.to_string_lossy()) {
            Ok(level) => Precedence::Level(Quantity::Constant(level)),
            Err(_) => return Err(content::unexpected("precedence", &forms, &found(&value))),
        },
        Value::Integer(_) | Value::Table(_) => Precedence::Level(parse_quantity(
            "precedence",
            "precedence",
            &value,
            registry,
        )?),
        other => return Err(content::unexpected("precedence", &forms, &found(other))),
    };
    Ok(MovementDef::new(
        precedence,
        required_relations(table, "jostles")?,
    ))
}

/// Reads a number declared as a count of `unit`s — a non-negative integer,
/// or a decimal string for a fractional one — or as `{ stat = ... }` naming a
/// registered entity stat.
fn parse_quantity(
    what: &str,
    unit: &str,
    value: &Value,
    registry: &ContentRegistry,
) -> crate::Result<Quantity> {
    let count_form = format!("a {unit} count");
    let forms = [
        count_form.as_str(),
        "a decimal string",
        "a { stat = ... } table",
    ];
    match value {
        Value::Integer(count) => Ok(Quantity::from(u32::try_from(*count).map_err(|_| {
            ScriptError::ContentError(format!(
                "{what} {count} must be a non-negative {unit} count"
            ))
        })?)),
        Value::String(decimal) => match content::fixed(&decimal.to_string_lossy()) {
            Ok(value) => Ok(Quantity::Constant(value)),
            Err(_) => Err(content::unexpected(what, &forms, &found(value))),
        },
        Value::Table(named) => {
            let name = required::<String>(named, "stat")?;
            let stat = registry.entity_stat(&name).ok_or_else(|| {
                ScriptError::ContentError(format!("{what} stat '{name}' is not defined"))
            })?;
            Ok(Quantity::Stat(stat))
        }
        other => Err(content::unexpected(what, &forms, &found(other))),
    }
}

/// Reads which cells around a shape something takes in: the keyword
/// `"inside"`, or a number of cells as [`parse_quantity`] reads one.
fn parse_area(what: &str, value: &Value, registry: &ContentRegistry) -> crate::Result<Area> {
    let forms = [
        "'inside'",
        "a cell count",
        "a decimal string",
        "a { stat = ... } table",
    ];
    match value {
        Value::String(keyword) if keyword == "inside" => Ok(Area::Inside),
        Value::String(decimal) => match content::fixed(&decimal.to_string_lossy()) {
            Ok(cells) => Ok(Area::Around(Quantity::Constant(cells))),
            Err(_) => Err(content::unexpected(what, &forms, &found(value))),
        },
        Value::Integer(_) | Value::Table(_) => {
            Ok(Area::Around(parse_quantity(what, "cell", value, registry)?))
        }
        other => Err(content::unexpected(what, &forms, &found(other))),
    }
}

/// Reads the `morphs` list: each entry names the destination type and the
/// terms — its course (see [`parse_course`]), `time` (a tick count, or
/// `{ stat = ... }` naming a registered entity stat), `placement`, `cancel`,
/// an optional `reason` defaulting to `change`, an optional `cost` block
/// shaped like a skill cost,
/// an optional `requires` list, and an optional `land_pool_carry` table naming,
/// for each pool it carries, how the landing fills it — `"share"`,
/// `"difference"`, `"clamp"`, `"full"` or `"initial"`.
fn parse_morphs(
    morphs: Vec<Table>,
    registry: &ContentRegistry,
) -> crate::Result<Vec<MorphTransition>> {
    let mut transitions = Vec::with_capacity(morphs.len());
    for entry in morphs {
        let into = required::<String>(&entry, "into")?;
        let course = parse_course(&entry, registry)?;
        let time = parse_quantity(
            "morph time",
            "tick",
            &required::<Value>(&entry, "time")?,
            registry,
        )?;
        let placement = content::morph_placement(&required::<String>(&entry, "placement")?)?;
        let cancel = content::morph_cancel(&required::<String>(&entry, "cancel")?)?;
        let reason = match optional::<String>(&entry, "reason")? {
            Some(name) => content::morph_reason(&name)?,
            None => MorphReason::Change,
        };
        let costs = match optional::<Table>(&entry, "cost")? {
            Some(cost) => parse_costs(&cost)?,
            None => Vec::new(),
        };
        let requires = parse_requires(&entry, registry)?;
        let land_pool_carry =
            parse_carries(&entry, "land_pool_carry", registry, content::pool_carry)?;
        transitions.push(MorphTransition::new(
            into,
            course,
            time,
            placement,
            cancel,
            reason,
            costs,
            requires,
            land_pool_carry,
        ));
    }
    Ok(transitions)
}

/// Reads how a transition gets to its destination: directly, with an optional
/// `interrupted = "reverts" | "dies"` (reverting when unsaid), or through
/// `via = { form = ..., enter_pool_carry = ..., interrupted = ... }`, whose
/// `interrupted` is `"dies"` or `{ reverts = <revert carry> }`. An
/// `interrupted` beside a `via` is refused: the interim form's own says it.
fn parse_course(entry: &Table, registry: &ContentRegistry) -> crate::Result<MorphCourse> {
    let Some(via) = optional::<Table>(entry, "via")? else {
        let interrupted = match optional::<String>(entry, "interrupted")? {
            Some(name) => content::morph_interrupted(&name)?,
            None => MorphInterrupted::Reverts,
        };
        return Ok(MorphCourse::Direct { interrupted });
    };
    if let Some(stray) = optional::<Value>(entry, "interrupted")? {
        return Err(content::unexpected(
            "morph interrupted",
            &["nothing beside a via, which says its own"],
            &found(&stray),
        ));
    }
    let interrupted = match required::<Value>(&via, "interrupted")? {
        Value::String(word)
            if word
                .to_str()
                .map_err(|error| field_error("via interrupted", error))?
                .as_ref()
                == "dies" =>
        {
            ViaInterrupted::Dies
        }
        Value::Table(interrupted) => ViaInterrupted::Reverts(parse_carries(
            &interrupted,
            "reverts",
            registry,
            content::revert_carry,
        )?),
        other => {
            return Err(content::unexpected(
                "via interrupted",
                &["\"dies\"", "a { reverts = ... } table"],
                &found(&other),
            ));
        }
    };
    Ok(MorphCourse::Via {
        form: required::<String>(&via, "form")?,
        enter_pool_carry: parse_carries(&via, "enter_pool_carry", registry, content::pool_carry)?,
        interrupted,
    })
}

/// Reads a `key = { <pool name> = <carry word>, ... }` table: how a landing
/// fills each pool it names. An absent key names none, leaving every pool as
/// it is.
fn parse_carries<T>(
    table: &Table,
    key: &str,
    registry: &ContentRegistry,
    carry: fn(&str) -> crate::Result<T>,
) -> crate::Result<BTreeMap<PoolId, T>> {
    let Some(named) = optional::<Table>(table, key)? else {
        return Ok(BTreeMap::new());
    };
    let mut carries = BTreeMap::new();
    for pair in named.pairs::<String, String>() {
        let (name, word) = pair.map_err(|error| field_error(key, error))?;
        let pool = registry
            .pool(&name)
            .ok_or_else(|| ScriptError::ContentError(format!("pool '{name}' is not defined")))?;
        carries.insert(pool, carry(&word)?);
    }
    Ok(carries)
}

/// Reads how a cast takes its caster's time: `cast = { point, period, pays,
/// refund }`, `point` and `period` in ticks or as `{ stat = ... }` tables,
/// `cast = "transient"` for a cast that lands without becoming an order, or
/// nothing at all for a cast that lands at once. An omitted `period` is the
/// point itself — no recovery. `pays` is `"start"`, with `refund` `"none"` or
/// `"full"`, or `"landing"`, with no `refund`.
fn parse_casting(table: &Table, registry: &ContentRegistry) -> crate::Result<Casting> {
    let cast = match optional::<Value>(table, "cast")? {
        None => return Ok(Casting::Instant),
        Some(Value::String(word)) if word == "transient" => return Ok(Casting::Transient),
        Some(Value::Table(cast)) => cast,
        Some(other) => {
            return Err(content::unexpected(
                "cast",
                &["'transient'", "a { point, pays, ... } table"],
                &found(&other),
            ));
        }
    };
    let point = parse_quantity(
        "cast point",
        "tick",
        &required::<Value>(&cast, "point")?,
        registry,
    )?;
    let period = match optional::<Value>(&cast, "period")? {
        Some(period) => parse_quantity("cast period", "tick", &period, registry)?,
        None => point,
    };
    let pays = required::<String>(&cast, "pays")?;
    let pays = match (pays.as_str(), optional::<String>(&cast, "refund")?) {
        ("start", Some(refund)) => PaymentPoint::AtStart(content::refund(&refund)?),
        ("start", None) => {
            return Err(ScriptError::ContentError(
                "a cast that pays at its start says its refund: 'none' or 'full'".to_string(),
            ));
        }
        ("landing", None) => PaymentPoint::AtLanding,
        ("landing", Some(_)) => {
            return Err(ScriptError::ContentError(
                "a cast that pays when it lands has nothing to refund".to_string(),
            ));
        }
        (other, _) => {
            return Err(content::unexpected(
                "cast payment",
                &["'start'", "'landing'"],
                &content::quoted(other),
            ));
        }
    };
    Ok(Casting::Delayed {
        point,
        period,
        pays,
    })
}

/// Reads how close an aim is cast from: its `range`, a cell count or a
/// `{ stat = ... }` table naming a registered entity stat, or nothing at all
/// for a cast that lands from wherever the caster stands.
fn parse_reach(table: &Table, registry: &ContentRegistry) -> crate::Result<Reach> {
    match optional::<Value>(table, "range")? {
        None => Ok(Reach::Wherever),
        Some(range) => Ok(Reach::Within(parse_area("cast range", &range, registry)?)),
    }
}

/// Reads an entity cast's effect: exactly one of `apply_buff`, `remove_buff`,
/// `damage`, `heal`, `field`, `watch`, `summon`, `relocate`, `change_owner`,
/// each naming its aim — `on` for who a buff, damage, heal or owner change
/// lands on, `at` for where a field, watch or summon acts, the journey's own
/// aims for a relocation. Buff names resolve in the entity-buff registry, field
/// names in the field registry, and a summoned type in the entity registry.
fn parse_entity_effect(
    table: &Table,
    registry: &ContentRegistry,
) -> crate::Result<EntityCastEffect> {
    let buff = |table: &Table| {
        let name = required::<String>(table, "buff")?;
        registry.entity_buff(&name).ok_or_else(|| {
            ScriptError::ContentError(format!("entity buff '{name}' is not defined"))
        })
    };
    if let Some(apply) = optional::<Table>(table, "apply_buff")? {
        Ok(EntityCastEffect::ApplyBuff {
            buff: buff(&apply)?,
            on: parse_recipient(&required::<Value>(&apply, "on")?, registry)?,
        })
    } else if let Some(remove) = optional::<Table>(table, "remove_buff")? {
        Ok(EntityCastEffect::RemoveBuff {
            buff: buff(&remove)?,
            on: parse_recipient(&required::<Value>(&remove, "on")?, registry)?,
        })
    } else if let Some(damage) = optional::<Table>(table, "damage")? {
        Ok(EntityCastEffect::Damage {
            amount: content::fixed(&required::<String>(&damage, "amount")?)?,
            on: parse_recipient(&required::<Value>(&damage, "on")?, registry)?,
        })
    } else if let Some(heal) = optional::<Table>(table, "heal")? {
        Ok(EntityCastEffect::Heal {
            amount: content::fixed(&required::<String>(&heal, "amount")?)?,
            on: parse_recipient(&required::<Value>(&heal, "on")?, registry)?,
        })
    } else if let Some(field) = optional::<Table>(table, "field")? {
        Ok(EntityCastEffect::Field {
            at: parse_spot(&required::<Value>(&field, "at")?, registry)?,
            field: field_id(&field, registry)?,
            area: parse_area("field area", &required::<Value>(&field, "area")?, registry)?,
            action: content::field_action(&required::<String>(&field, "action")?)?,
        })
    } else if let Some(watch) = optional::<Table>(table, "watch")? {
        Ok(EntityCastEffect::Watch {
            at: parse_spot(&required::<Value>(&watch, "at")?, registry)?,
            area: parse_area("watch area", &required::<Value>(&watch, "area")?, registry)?,
            duration: parse_quantity(
                "watch duration",
                "tick",
                &required::<Value>(&watch, "duration")?,
                registry,
            )?,
            detection: parse_detection(&watch)?,
        })
    } else if let Some(summon) = optional::<Table>(table, "summon")? {
        let name = required::<String>(&summon, "entity")?;
        let entity_type = registry.type_id(&name).ok_or_else(|| {
            ScriptError::ContentError(format!("entity type '{name}' is not defined"))
        })?;
        Ok(EntityCastEffect::Summon {
            at: parse_summon_at(&required::<Value>(&summon, "at")?, registry)?,
            entity_type,
            count: parse_quantity(
                "summon count",
                "unit",
                &required::<Value>(&summon, "count")?,
                registry,
            )?,
            placement: content::summon_placement(&required::<String>(&summon, "placement")?)?,
            landing: content::landing(&required::<String>(&summon, "landing")?)?,
            within: match optional::<Vec<Table>>(&summon, "within")? {
                Some(rules) => parse_field_placement(&rules, registry)?,
                None => Vec::new(),
            },
            arrives: content::summon_arrival(&required::<String>(&summon, "arrives")?)?,
        })
    } else if let Some(relocate) = optional::<Table>(table, "relocate")? {
        Ok(EntityCastEffect::Relocate {
            journey: Box::new(parse_journey(
                &required::<Value>(&relocate, "journey")?,
                registry,
            )?),
            landing: content::landing(&required::<String>(&relocate, "landing")?)?,
        })
    } else if let Some(change) = optional::<Table>(table, "change_owner")? {
        let (whom, reach) = parse_standing_aim(&required::<Value>(&change, "on")?, registry)?;
        Ok(EntityCastEffect::ChangeOwner {
            whom,
            reach,
            scope: content::owner_change_scope(&required::<String>(&change, "scope")?)?,
            supply: content::supply_cap(&required::<String>(&change, "supply")?)?,
        })
    } else {
        Err(ScriptError::ContentError(
            "skill effect must be one of apply_buff, remove_buff, damage, heal, field, watch, summon, relocate, or change_owner"
                .to_string(),
        ))
    }
}

/// Reads a relocation's journey: a table with exactly one of `from_caster`
/// or `from_aim`, each `{ party, to }`, or `swap`, an aim at something
/// standing.
fn parse_journey(value: &Value, registry: &ContentRegistry) -> crate::Result<Journey> {
    let Value::Table(table) = value else {
        return Err(content::unexpected(
            "relocation journey",
            &[
                "a { from_caster = ... } table",
                "a { from_aim = ... } table",
                "a { swap = ... } table",
            ],
            &found(value),
        ));
    };
    let from_caster = optional::<Table>(table, "from_caster")?;
    let from_aim = optional::<Table>(table, "from_aim")?;
    let swap = optional::<Value>(table, "swap")?;
    match (from_caster, from_aim, swap) {
        (Some(trip), None, None) => Ok(Journey::FromCaster {
            party: parse_caster_party(&required::<Value>(&trip, "party")?, registry)?,
            to: parse_from_caster_to(&required::<Table>(&trip, "to")?, registry)?,
        }),
        (None, Some(trip), None) => Ok(Journey::FromAim {
            party: parse_aim_party(&required::<Table>(&trip, "party")?, registry)?,
            to: parse_from_aim_to(&required::<Value>(&trip, "to")?)?,
        }),
        (None, None, Some(aim)) => {
            let (whom, reach) = parse_standing_aim(&aim, registry)?;
            Ok(Journey::Swap { whom, reach })
        }
        _ => Err(ScriptError::ContentError(
            "a relocation journey table must have exactly one of 'from_caster', 'from_aim' or 'swap'"
                .to_string(),
        )),
    }
}

/// Reads who a relocation gathers at the caster: `"caster"`, or a table with
/// exactly one of `caster_and_around` or `around`, each a [`parse_gathering`]
/// table.
fn parse_caster_party(value: &Value, registry: &ContentRegistry) -> crate::Result<CasterParty> {
    keyword_or_table(
        "party at the caster",
        value,
        &[("caster", CasterParty::Caster)],
        &[
            "a { caster_and_around = ... } table",
            "an { around = ... } table",
        ],
        |table| {
            let caster_and_around = optional::<Table>(table, "caster_and_around")?;
            let around = optional::<Table>(table, "around")?;
            match (caster_and_around, around) {
                (Some(gathering), None) => Ok(CasterParty::CasterAndAround(parse_gathering(
                    &gathering, registry,
                )?)),
                (None, Some(gathering)) => {
                    Ok(CasterParty::Around(parse_gathering(&gathering, registry)?))
                }
                _ => Err(ScriptError::ContentError(
                    "a party at the caster table must have exactly one of 'caster_and_around' or 'around'"
                        .to_string(),
                )),
            }
        },
    )
}

/// Reads who a relocation gathers at the aim: a table with exactly one of
/// `target`, an aim at something standing, or `around`, a
/// [`parse_gathering`] table that also names the aim it lies `at`.
fn parse_aim_party(table: &Table, registry: &ContentRegistry) -> crate::Result<AimParty> {
    let target = optional::<Value>(table, "target")?;
    let around = optional::<Table>(table, "around")?;
    match (target, around) {
        (Some(aim), None) => {
            let (whom, reach) = parse_standing_aim(&aim, registry)?;
            Ok(AimParty::Target { whom, reach })
        }
        (None, Some(around)) => Ok(AimParty::Around {
            at: parse_away(&required::<Value>(&around, "at")?, registry)?,
            gathering: parse_gathering(&around, registry)?,
        }),
        _ => Err(ScriptError::ContentError(
            "a party at the aim table must have exactly one of 'target' or 'around'".to_string(),
        )),
    }
}

/// Reads where a party gathered at the caster goes: a table with exactly one
/// of `aim`, an aim away from the caster, or `home`, the kinds a home is.
fn parse_from_caster_to(table: &Table, registry: &ContentRegistry) -> crate::Result<FromCasterTo> {
    let aim = optional::<Value>(table, "aim")?;
    let home = optional::<Value>(table, "home")?;
    match (aim, home) {
        (Some(aim), None) => Ok(FromCasterTo::Aim(parse_away(&aim, registry)?)),
        (None, Some(home)) => Ok(FromCasterTo::Home(parse_kinds(&home, "relocation home")?)),
        _ => Err(ScriptError::ContentError(
            "a destination from the caster table must have exactly one of 'aim' or 'home'"
                .to_string(),
        )),
    }
}

/// Reads where a party gathered at the aim goes: `"caster"`, or `{ home =
/// kinds }`.
fn parse_from_aim_to(value: &Value) -> crate::Result<FromAimTo> {
    keyword_or_table(
        "destination from the aim",
        value,
        &[("caster", FromAimTo::Caster)],
        &["a { home = ... } table"],
        |table| {
            Ok(FromAimTo::Home(parse_kinds(
                &required::<Value>(table, "home")?,
                "relocation home",
            )?))
        },
    )
}

/// Reads the bodies a relocation gathers: `{ area, relations, kinds, sight,
/// count, shortfall }`, where `sight` is `"blind"` or `"seen"` and `count` is
/// `"all"` or `{ at_most = n }`.
fn parse_gathering(table: &Table, registry: &ContentRegistry) -> crate::Result<Gathering> {
    Ok(Gathering {
        area: parse_area(
            "relocation area",
            &required::<Value>(table, "area")?,
            registry,
        )?,
        relations: required_relations(table, "relations")?,
        kinds: parse_kinds(&required::<Value>(table, "kinds")?, "relocation kinds")?,
        sight: content::gather_sight(&required::<String>(table, "sight")?)?,
        count: parse_count(&required::<Value>(table, "count")?, registry)?,
        shortfall: content::shortfall(&required::<String>(table, "shortfall")?)?,
    })
}

/// Reads how many bodies a gathering takes: `"all"`, or `{ at_most = n }`,
/// `n` a body count or `{ stat = ... }`.
fn parse_count(value: &Value, registry: &ContentRegistry) -> crate::Result<Count> {
    keyword_or_table(
        "relocation count",
        value,
        &[("all", Count::All)],
        &["an { at_most = n } table"],
        |table| {
            Ok(Count::AtMost(parse_quantity(
                "relocation count",
                "body",
                &required::<Value>(table, "at_most")?,
                registry,
            )?))
        },
    )
}

/// Reads a network definition: `carries` and `boarding`, whom it lets in;
/// `capacity`, the cargo size the bodies inside may add up to; and `fate`,
/// what becomes of them when its last gateway is lost.
fn parse_network(table: &Table) -> crate::Result<NetworkDef> {
    Ok(NetworkDef::new(
        parse_kinds(&required::<Value>(table, "carries")?, "carries")?,
        required_relations(table, "boarding")?,
        required::<u32>(table, "capacity")?,
        content::passenger_fate(&required::<String>(table, "fate")?)?,
    ))
}

/// Reads a tunnel definition: `carries` and `boarding`, whom it lets in;
/// `other_end_lost`, what one end does when the other is lost; and its
/// `passage` (see [`parse_passage`]).
fn parse_tunnel(table: &Table) -> crate::Result<TunnelDef> {
    Ok(TunnelDef::new(
        parse_kinds(&required::<Value>(table, "carries")?, "carries")?,
        required_relations(table, "boarding")?,
        content::other_end_lost(&required::<String>(table, "other_end_lost")?)?,
        parse_passage(&required::<Value>(table, "passage")?)?,
    ))
}

/// Reads what entering a tunnel does: `"crosses"`, or `{ held = { capacity,
/// fate } }`.
fn parse_passage(value: &Value) -> crate::Result<Passage> {
    keyword_or_table(
        "passage",
        value,
        &[("crosses", Passage::Crosses)],
        &["a { held = ... } table"],
        |table| {
            let held = required::<Table>(table, "held")?;
            Ok(Passage::Held {
                capacity: required::<u32>(&held, "capacity")?,
                fate: content::passenger_fate(&required::<String>(&held, "fate")?)?,
            })
        },
    )
}

/// Reads what an entity holds others as: a `transporter` table — `carries`,
/// `boarding`, `fate`, `conduct` — or a `gateway` table — what it joins and
/// its `doors` — never both; `None` with neither.
fn parse_holder(table: &Table, registry: &ContentRegistry) -> crate::Result<Option<Holder>> {
    let transporter = optional::<Table>(table, "transporter")?;
    let gateway = optional::<Table>(table, "gateway")?;
    match (transporter, gateway) {
        (Some(transporter), None) => {
            let carries = parse_kinds(&required::<Value>(&transporter, "carries")?, "carries")?;
            let boarding = required_relations(&transporter, "boarding")?;
            let fate = required::<String>(&transporter, "fate")?;
            let conduct = required::<String>(&transporter, "conduct")?;
            Ok(Some(Holder::Transporter(TransporterDef::new(
                carries,
                boarding,
                content::passenger_fate(&fate)?,
                content::passenger_conduct(&conduct)?,
            ))))
        }
        (None, Some(gateway)) => Ok(Some(Holder::Gateway(GatewayDef::new(
            parse_joins(&gateway, registry)?,
            content::doors(&required::<String>(&gateway, "doors")?)?,
        )))),
        (None, None) => Ok(None),
        (Some(_), Some(_)) => Err(ScriptError::ContentError(
            "an entity holds others as a 'transporter' or a 'gateway', not both".to_string(),
        )),
    }
}

/// Reads what a gateway joins: exactly one of `network` or `tunnel`,
/// each a registered name.
fn parse_joins(gateway: &Table, registry: &ContentRegistry) -> crate::Result<Joins> {
    let network = optional::<String>(gateway, "network")?;
    let tunnel = optional::<String>(gateway, "tunnel")?;
    match (network, tunnel) {
        (Some(name), None) => Ok(Joins::Network(registry.network(&name).ok_or_else(
            || ScriptError::ContentError(format!("network '{name}' is not defined")),
        )?)),
        (None, Some(name)) => Ok(Joins::Tunnel(registry.tunnel(&name).ok_or_else(|| {
            ScriptError::ContentError(format!("tunnel '{name}' is not defined"))
        })?)),
        _ => Err(ScriptError::ContentError(
            "a gateway table must have exactly one of 'network' or 'tunnel'".to_string(),
        )),
    }
}

/// Reads a field definition: the `terrains` its cells lie on — `"any"` or a
/// terrain mask — the layer mask it `spreads_on`, its `decay` — `"instant"`,
/// `"never"`, or a `{ cycle = ticks }` table — whom it `watches`, a
/// `{ of = relations }` table, none unless declared — what it
/// `blocks_sight`, a `{ height, of }` table, nothing unless declared — and its
/// `detection`, the layer mask of what it reveals, blind unless declared (a
/// watch's `detection` reads the same).
fn parse_field(table: &Table) -> crate::Result<FieldDef> {
    let terrains = parse_terrains(&required::<Value>(table, "terrains")?)?;
    let spreads_on = LayerMask::from(required::<u32>(table, "spreads_on")?);
    let decay = parse_field_decay(required::<Value>(table, "decay")?)?;
    let watches = optional::<Table>(table, "watches")?
        .map(|watches| -> crate::Result<FieldWatch> {
            Ok(FieldWatch::new(required_relations(&watches, "of")?))
        })
        .transpose()?;
    Ok(FieldDef::new(
        terrains,
        spreads_on,
        decay,
        watches,
        parse_blocks_sight(table)?,
        parse_detection(table)?,
    ))
}

/// Reads what a declaration `blocks_sight`: a `{ height, of }` table — the
/// levels its top rises above where it stands, and whose sight it blocks —
/// nothing unless declared.
fn parse_blocks_sight(table: &Table) -> crate::Result<Option<SightBlock>> {
    optional::<Table>(table, "blocks_sight")?
        .map(|block| {
            Ok(SightBlock::new(
                required::<u32>(&block, "height")?,
                required_relations(&block, "of")?,
            ))
        })
        .transpose()
}

/// Reads a domain: the `layer` its bodies are in, the `terrains` they may be
/// over and how they cross a cliff, `cliff_crossing`, absent on a layer at one level.
fn parse_domain(table: &Table) -> crate::Result<DomainDef> {
    let layer = LayerId::from(required::<u32>(table, "layer")?);
    let terrains = parse_terrains(&required::<Value>(table, "terrains")?)?;
    let cliff_crossing = optional::<String>(table, "cliff_crossing")?
        .map(|cliff_crossing| content::cliff_crossing(&cliff_crossing))
        .transpose()?;
    Ok(DomainDef::new(layer, terrains, cliff_crossing))
}

/// Reads a layer's `level`: one level, or a `{ from, to }` range.
fn parse_layer_level(value: &Value) -> crate::Result<LayerLevel> {
    match value {
        Value::Integer(level) => {
            Ok(LayerLevel::At(u32::try_from(*level).map_err(|_| {
                content::unexpected("level", &["a level"], &level.to_string())
            })?))
        }
        Value::Table(range) => Ok(LayerLevel::Range {
            from: required::<u32>(range, "from")?,
            to: required::<u32>(range, "to")?,
        }),
        other => Err(content::unexpected(
            "level",
            &["a level", "a { from, to } range"],
            &found(other),
        )),
    }
}

/// Reads a terrain set: `"any"`, or a terrain mask.
fn parse_terrains(value: &Value) -> crate::Result<Terrains> {
    match value {
        Value::String(any) if any == "any" => Ok(Terrains::Any),
        Value::Integer(terrains) => Ok(Terrains::Only(TerrainMask::from(
            u32::try_from(*terrains).map_err(|_| {
                content::unexpected("terrains", &["a terrain mask"], &terrains.to_string())
            })?,
        ))),
        other => Err(content::unexpected(
            "terrains",
            &["'any'", "a terrain mask"],
            &found(other),
        )),
    }
}

/// Reads what a cover detects: its `detection` layer mask, or blind when none
/// is declared.
fn parse_detection(table: &Table) -> crate::Result<Detection> {
    match optional::<u32>(table, "detection")? {
        None => Ok(Detection::Blind),
        Some(layers) => Ok(Detection::Reveals(LayerMask::from(layers))),
    }
}

/// Reads a field's decay: `"instant"`, `"never"`, or `{ cycle = ticks }`.
fn parse_field_decay(value: Value) -> crate::Result<FieldDecay> {
    match &value {
        Value::String(name) if name == "instant" => Ok(FieldDecay::Instant),
        Value::String(name) if name == "never" => Ok(FieldDecay::Never),
        Value::Table(gradual) => Ok(FieldDecay::Gradual {
            cycle: required::<u32>(gradual, "cycle")?,
        }),
        other => Err(content::unexpected(
            "field decay",
            &["'instant'", "'never'", "a { cycle = ... } table"],
            &found(other),
        )),
    }
}

/// Reads a source's growth: `"instant"` or `{ cycle = ticks, starts_at =
/// area }`.
fn parse_field_growth(value: Value, registry: &ContentRegistry) -> crate::Result<FieldGrowth> {
    match &value {
        Value::String(name) if name == "instant" => Ok(FieldGrowth::Instant),
        Value::Table(gradual) => Ok(FieldGrowth::Gradual {
            cycle: required::<u32>(gradual, "cycle")?,
            starts_at: parse_area(
                "growth start",
                &required::<Value>(gradual, "starts_at")?,
                registry,
            )?,
        }),
        other => Err(content::unexpected(
            "field growth",
            &["'instant'", "a { cycle = ..., starts_at = ... } table"],
            &found(other),
        )),
    }
}

/// Reads what a source projects while idle, declared under `what`: `"full"`,
/// `"nothing"`, or `{ held = area }`.
fn parse_emission(what: &str, value: Value, registry: &ContentRegistry) -> crate::Result<Emission> {
    keyword_or_table(
        what,
        &value,
        &[("full", Emission::Full), ("nothing", Emission::Nothing)],
        &["a { held = area } table"],
        |held| {
            Ok(Emission::Held(parse_area(
                "held area",
                &required::<Value>(held, "held")?,
                registry,
            )?))
        },
    )
}

/// Reads one effect a buff or a field has on an entity: `"disable"`,
/// `"conceal"`, or entity modifiers (see [`parse_entity_modifiers`]).
fn parse_entity_effect_kind(
    value: Value,
    registry: &ContentRegistry,
) -> crate::Result<EntityEffect> {
    match &value {
        Value::String(name) if name == "disable" => Ok(EntityEffect::Disable),
        Value::String(name) if name == "conceal" => Ok(EntityEffect::Conceal),
        Value::Table(table) => Ok(EntityEffect::Modifiers(parse_entity_modifiers(
            table, registry,
        )?)),
        other => Err(content::unexpected(
            "entity effect",
            &[
                "'disable'",
                "'conceal'",
                "a { stats = ... } or { pool_maximums = ..., pool_shift = ... } table",
            ],
            &found(other),
        )),
    }
}

/// Reads how long a buff lasts: `"forever"`, `{ ticks = n }`,
/// `{ upkeep = { cost = <cost table>, period = ticks } }` — the cost table a
/// skill's `cost` takes, paid once every `period` ticks — or
/// `{ as_long_as = <requirement> }`, held for as long as the carrier meets it —
/// a bare list of requirements reading as all of them.
fn parse_lasting(value: Value, registry: &ContentRegistry) -> crate::Result<Lasting> {
    match &value {
        Value::String(name) if name == "forever" => Ok(Lasting::Forever),
        Value::Table(table) => match (
            optional::<u32>(table, "ticks")?,
            optional::<Table>(table, "upkeep")?,
            optional::<Value>(table, "as_long_as")?,
        ) {
            (Some(ticks), None, None) => Ok(Lasting::For(ticks)),
            (None, Some(upkeep), None) => Ok(Lasting::Upkeep {
                costs: parse_costs(&required::<Table>(&upkeep, "cost")?)?,
                period: required::<u32>(&upkeep, "period")?,
            }),
            (None, None, Some(requirement)) => Ok(Lasting::While(match &requirement {
                Value::Table(table) => {
                    match parse_requirement_group("as_long_as", table, registry)? {
                        Group::One(requirement) => requirement,
                        Group::List(list) => Requirement::All(list),
                    }
                }
                _ => parse_requirement(&requirement, registry)?,
            })),
            (Some(_), Some(_), _)
            | (Some(_), _, Some(_))
            | (_, Some(_), Some(_))
            | (None, None, None) => Err(ScriptError::ContentError(
                "a lasting table names exactly one of ticks, upkeep, or as_long_as".to_string(),
            )),
        },
        other => Err(content::unexpected(
            "lasting",
            &[
                "'forever'",
                "a { ticks = ... } table",
                "a { upkeep = ... } table",
                "a { as_long_as = ... } table",
            ],
            &found(other),
        )),
    }
}

/// A Lua value as an error message names it: a string by its quoted text,
/// anything else by its type.
fn found(value: &Value) -> String {
    match value {
        Value::String(text) => content::quoted(&text.to_string_lossy()),
        other => other.type_name().to_string(),
    }
}

/// Resolves the `field` entry of `table` in the field registry.
fn field_id(table: &Table, registry: &ContentRegistry) -> crate::Result<FieldId> {
    field_by_name(&required::<String>(table, "field")?, registry)
}

/// Resolves a field by the name content gave it.
fn field_by_name(name: &str, registry: &ContentRegistry) -> crate::Result<FieldId> {
    registry
        .field(name)
        .ok_or_else(|| ScriptError::ContentError(format!("field '{name}' is not defined")))
}

/// Reads the `field_sources` list: each entry names a `field`, an `area`, a
/// `growth` — `"instant"` or `{ cycle = ticks, starts_at = area }` —
/// and what it projects `while_rising` and `while_disabled`: `"full"`,
/// `"nothing"`, or `{ held = area }`.
fn parse_field_sources(
    sources: &[Table],
    registry: &ContentRegistry,
) -> crate::Result<Vec<FieldSourceDef>> {
    sources
        .iter()
        .map(|entry| {
            let growth = parse_field_growth(required::<Value>(entry, "growth")?, registry)?;
            Ok(FieldSourceDef::new(
                field_id(entry, registry)?,
                parse_area(
                    "field source area",
                    &required::<Value>(entry, "area")?,
                    registry,
                )?,
                growth,
                parse_emission(
                    "while_rising",
                    required::<Value>(entry, "while_rising")?,
                    registry,
                )?,
                parse_emission(
                    "while_disabled",
                    required::<Value>(entry, "while_disabled")?,
                    registry,
                )?,
            ))
        })
        .collect()
}

/// Reads the `on_stand` list: each entry is one act, named by its one verb
/// key — `field = { field, area, action }` covers or clears a field around
/// the footprint.
fn parse_on_stand(acts: &[Table], registry: &ContentRegistry) -> crate::Result<Vec<StandingAct>> {
    acts.iter()
        .map(|entry| {
            if let Some(field) = optional::<Table>(entry, "field")? {
                Ok(StandingAct::Field {
                    field: field_id(&field, registry)?,
                    area: parse_area(
                        "standing act area",
                        &required::<Value>(&field, "area")?,
                        registry,
                    )?,
                    action: content::field_action(&required::<String>(&field, "action")?)?,
                })
            } else {
                Err(ScriptError::ContentError(
                    "standing act must carry a field = { ... } table".to_string(),
                ))
            }
        })
        .collect()
}

/// Reads the `docks` list: each entry the cell offset `at` its annex stands
/// on and the annex types it `accepts`.
fn parse_docks(docks: Vec<Table>) -> crate::Result<Vec<(CellPos, Kinds)>> {
    let mut out = Vec::with_capacity(docks.len());
    for dock in docks {
        let at = required::<Table>(&dock, "at")?;
        let at = CellPos::new(
            at.get::<u32>(1)
                .map_err(|error| field_error("dock x", error))?,
            at.get::<u32>(2)
                .map_err(|error| field_error("dock y", error))?,
        );
        out.push((
            at,
            parse_kinds(&required::<Value>(&dock, "accepts")?, "dock accepts")?,
        ));
    }
    Ok(out)
}

/// Reads an `annex` table: what it does `alone`, and who may `claim` it.
fn parse_annex(table: &Table) -> crate::Result<(AloneConduct, AnnexClaim)> {
    let alone = parse_annex_alone(required::<Value>(table, "alone")?)?;
    let claim = content::annex_claim(&required::<String>(table, "claim")?)?;
    Ok((alone, claim))
}

/// Reads what an annex with no primary does: `"razed"`, or a table naming its
/// `work` and its `life`.
fn parse_annex_alone(value: Value) -> crate::Result<AloneConduct> {
    match &value {
        Value::String(name) if name == "razed" => Ok(AloneConduct::Razed),
        Value::Table(standing) => Ok(AloneConduct::Standing {
            work: content::annex_work(&required::<String>(standing, "work")?)?,
            life: parse_annex_life(required::<Value>(standing, "life")?)?,
        }),
        other => Err(content::unexpected(
            "what an annex does alone",
            &[
                &content::quoted("razed"),
                "a { work = ..., life = ... } table",
            ],
            &found(other),
        )),
    }
}

/// Reads what time does to an annex with no primary: `"endures"`, or
/// `{ fades = health per tick }`.
fn parse_annex_life(value: Value) -> crate::Result<AnnexLife> {
    match &value {
        Value::String(name) if name == "endures" => Ok(AnnexLife::Endures),
        Value::Table(fading) => Ok(AnnexLife::Fades {
            per_tick: content::fixed(&required::<String>(fading, "fades")?)?,
        }),
        other => Err(content::unexpected(
            "an annex life",
            &[&content::quoted("endures"), "a { fades = ... } table"],
            &found(other),
        )),
    }
}

/// Reads the `requires` field: absent means nothing required, otherwise
/// [`parse_requirement_group`].
fn parse_requires(table: &Table, registry: &ContentRegistry) -> crate::Result<Vec<Requirement>> {
    let Some(entries) = optional::<Table>(table, "requires")? else {
        return Ok(Vec::new());
    };
    match parse_requirement_group("requires", &entries, registry)? {
        Group::One(requirement) => Ok(vec![requirement]),
        Group::List(list) => Ok(list),
    }
}

/// Reads a `what` table that is either a bare list of requirements or a
/// single requirement naming one of its keys — never both.
fn parse_requirement_group(
    what: &str,
    table: &Table,
    registry: &ContentRegistry,
) -> crate::Result<Group> {
    if names_requirement_key(table)? {
        Ok(Group::One(parse_requirement(
            &Value::Table(table.clone()),
            registry,
        )?))
    } else {
        Ok(Group::List(parse_requirement_list(what, table, registry)?))
    }
}

/// Whether `table` names any requirement key.
fn names_requirement_key(table: &Table) -> crate::Result<bool> {
    for key in REQUIREMENT_KEYS {
        if optional::<Value>(table, key)?.is_some() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Reads one requirement: `"risen"`, `"idle"`, an `{ all = { ... } }` or
/// `{ any = { ... } }` node, an `{ unless = <requirement> }` negation, or a
/// table naming exactly one leaf — `{ entity_type = }`, `{ tag = }`,
/// `{ research = }`, `{ annexed = }`, `{ health = <bound> }`,
/// `{ energy = <bound> }`, `{ stat = "name", <bound keys> }`,
/// `{ idle_for = ticks }`, `{ unhurt_for = ticks }`, or
/// `{ over = <terrains> | "any", coverage = "every" | "any", layers = <layers> }`
/// — a bound naming exactly one of `under`, `at_least`, `under_share` or
/// `at_least_share`.
fn parse_requirement(value: &Value, registry: &ContentRegistry) -> crate::Result<Requirement> {
    let entry = match value {
        Value::String(name) if name == "risen" => return Ok(Requirement::Risen),
        Value::String(name) if name == "idle" => return Ok(Requirement::Idle),
        Value::Table(entry) => entry,
        other => {
            return Err(content::unexpected(
                "a requirement",
                &[
                    "'risen'",
                    "'idle'",
                    "an { all = ... } or { any = ... } table",
                    "a table naming one of unless, entity_type, tag, research, annexed, health, energy, stat, idle_for, unhurt_for, or over",
                ],
                &found(other),
            ));
        }
    };
    if entry.raw_len() > 0 {
        return Err(ScriptError::ContentError(
            if names_requirement_key(entry)? {
                "a requirement table names a requirement or lists requirements, not both"
            } else {
                "a list of requirements inside a list is written as { all = { ... } } or { any = { ... } }"
            }
            .to_string(),
        ));
    }
    // The shape is judged before any name is resolved, so an entry naming two
    // kinds reads as the shape error it is rather than as a failed lookup.
    let mut named: Vec<&str> = Vec::new();
    for key in REQUIREMENT_KEYS {
        if optional::<Value>(entry, key)?.is_some() {
            named.push(key);
        }
    }
    let [key] = named[..] else {
        return Err(ScriptError::ContentError(
            "a requirement names exactly one of all, any, unless, entity_type, tag, research, annexed, health, energy, stat, idle_for, unhurt_for, or over".to_string(),
        ));
    };
    match key {
        "all" => Ok(Requirement::All(parse_requirement_list(
            "all",
            &required::<Table>(entry, "all")?,
            registry,
        )?)),
        "any" => Ok(Requirement::Any(parse_requirement_list(
            "any",
            &required::<Table>(entry, "any")?,
            registry,
        )?)),
        "unless" => Ok(Requirement::Unless(Box::new(parse_requirement(
            &required::<Value>(entry, "unless")?,
            registry,
        )?))),
        "entity_type" => Ok(Requirement::EntityType(required::<String>(
            entry,
            "entity_type",
        )?)),
        "tag" => Ok(Requirement::Tag(required::<String>(entry, "tag")?)),
        "research" => Ok(Requirement::Research(research_by_name(
            &required::<String>(entry, "research")?,
            registry,
        )?)),
        "annexed" => Ok(Requirement::Annexed(required::<String>(entry, "annexed")?)),
        "health" => Ok(Requirement::Health(parse_bound(
            "health",
            &required::<Table>(entry, "health")?,
        )?)),
        "energy" => Ok(Requirement::Energy(parse_bound(
            "energy",
            &required::<Table>(entry, "energy")?,
        )?)),
        "stat" => {
            let name = required::<String>(entry, "stat")?;
            let stat = registry.entity_stat(&name).ok_or_else(|| {
                ScriptError::ContentError(format!(
                    "a requirement names the stat '{name}', which is not registered"
                ))
            })?;
            Ok(Requirement::Stat {
                stat,
                bound: parse_bound("stat", entry)?,
            })
        }
        "idle_for" => Ok(Requirement::IdleFor(required::<u32>(entry, "idle_for")?)),
        "unhurt_for" => Ok(Requirement::UnhurtFor(required::<u32>(
            entry,
            "unhurt_for",
        )?)),
        "over" => Ok(Requirement::Over {
            terrains: parse_terrains(&required::<Value>(entry, "over")?)?,
            coverage: content::coverage(&required::<String>(entry, "coverage")?)?,
            layers: LayerMask::from(required::<u32>(entry, "layers")?),
        }),
        _ => unreachable!("the key was drawn from the list above"),
    }
}

/// Reads the entries of a requirement list — the `requires` field or an
/// `as_long_as` list itself, or the list under an `all` or `any` node — each
/// index from 1 to its length holding one.
fn parse_requirement_list(
    field: &str,
    list: &Table,
    registry: &ContentRegistry,
) -> crate::Result<Vec<Requirement>> {
    if names_requirement_key(list)? {
        return Err(ScriptError::ContentError(
            "a requirement table names a requirement or lists requirements, not both".to_string(),
        ));
    }
    let length = list.raw_len();
    let mut stray: Vec<String> = Vec::new();
    for pair in list.clone().pairs::<Value, Value>() {
        let (key, _) = pair.map_err(|error| field_error(field, error))?;
        match key {
            Value::Integer(index) if (1..=length as i64).contains(&index) => {}
            Value::Integer(index) => stray.push(format!("[{index}]")),
            other => stray.push(found(&other)),
        }
    }
    // Lua walks a table's keys in no fixed order, so the one named is the
    // first in sorted order.
    stray.sort();
    if let Some(key) = stray.first() {
        return Err(ScriptError::ContentError(format!(
            "{field} lists requirements and also names {key}, which is none of them"
        )));
    }
    (1..=length)
        .map(|index| {
            match list
                .raw_get::<Value>(index)
                .map_err(|error| field_error(field, error))?
            {
                Value::Nil => Err(ScriptError::ContentError(format!(
                    "{field} has no requirement at {index}"
                ))),
                entry => parse_requirement(&entry, registry),
            }
        })
        .collect()
}

/// Reads the limit a `what` requirement compares against: exactly one of
/// `under`, `at_least` (an amount) or `under_share`, `at_least_share` (a
/// fraction of the reference), each a whole number or a decimal string.
fn parse_bound(what: &str, table: &Table) -> crate::Result<Bound> {
    match (
        optional::<Value>(table, "under")?,
        optional::<Value>(table, "at_least")?,
        optional::<Value>(table, "under_share")?,
        optional::<Value>(table, "at_least_share")?,
    ) {
        (Some(value), None, None, None) => {
            Ok(Bound::Amount(Threshold::Under(fixed_value(what, &value)?)))
        }
        (None, Some(value), None, None) => Ok(Bound::Amount(Threshold::AtLeast(fixed_value(
            what, &value,
        )?))),
        (None, None, Some(value), None) => {
            Ok(Bound::Share(Threshold::Under(fixed_value(what, &value)?)))
        }
        (None, None, None, Some(value)) => {
            Ok(Bound::Share(Threshold::AtLeast(fixed_value(what, &value)?)))
        }
        _ => Err(ScriptError::ContentError(format!(
            "a {what} requirement names exactly one of under, at_least, under_share, or at_least_share"
        ))),
    }
}

/// Resolves a research by the name content gave it.
fn research_by_name(name: &str, registry: &ContentRegistry) -> crate::Result<ResearchId> {
    registry
        .research(name)
        .ok_or_else(|| ScriptError::ContentError(format!("research '{name}' is not defined")))
}

/// Reads the `field_placement` list: each entry either `requires` a field
/// (with `of` and `coverage`) or `forbids` one.
fn parse_field_placement(
    rules: &[Table],
    registry: &ContentRegistry,
) -> crate::Result<Vec<FieldPlacement>> {
    rules
        .iter()
        .map(|entry| {
            let resolve = |name: String| field_by_name(&name, registry);
            match (
                optional::<String>(entry, "requires")?,
                optional::<String>(entry, "forbids")?,
            ) {
                (Some(name), None) => Ok(FieldPlacement::Requires {
                    field: resolve(name)?,
                    of: required_relations(entry, "of")?,
                    coverage: content::coverage(&required::<String>(entry, "coverage")?)?,
                }),
                (None, Some(name)) => Ok(FieldPlacement::Forbids {
                    field: resolve(name)?,
                }),
                (Some(_), Some(_)) | (None, None) => Err(ScriptError::ContentError(
                    "a field placement rule names exactly one of requires or forbids".to_string(),
                )),
            }
        })
        .collect()
}

/// Reads the `field_effects` list: each entry names a `field`, `of` and
/// `coverage`, optional `inside` and `outside` lists of entity effects —
/// entity modifiers (see [`parse_entity_modifiers`]), `"disable"`, or
/// `"conceal"` — and an optional `holds_while` requirement the bearer must
/// also meet.
fn parse_field_effects(
    effects: &[Table],
    registry: &ContentRegistry,
) -> crate::Result<Vec<FieldEffect>> {
    let side = |entry: &Table, key: &str| -> crate::Result<Vec<EntityEffect>> {
        match optional::<Vec<Value>>(entry, key)? {
            Some(values) => values
                .into_iter()
                .map(|value| parse_entity_effect_kind(value, registry))
                .collect(),
            None => Ok(Vec::new()),
        }
    };
    effects
        .iter()
        .map(|entry| {
            let inside = side(entry, "inside")?;
            let outside = side(entry, "outside")?;
            let holds_while = optional::<Value>(entry, "holds_while")?
                .map(|requirement| parse_requirement(&requirement, registry))
                .transpose()?;
            Ok(FieldEffect::new(
                field_id(entry, registry)?,
                required_relations(entry, "of")?,
                content::coverage(&required::<String>(entry, "coverage")?)?,
                inside,
                outside,
                holds_while,
            ))
        })
        .collect()
}

/// Reads a player cast's effect: exactly one of `apply_buff` and
/// `remove_buff`. Buff names resolve in the player-buff registry.
fn parse_player_effect(
    table: &Table,
    registry: &ContentRegistry,
) -> crate::Result<PlayerCastEffect> {
    if let Some(name) = optional::<String>(table, "apply_buff")? {
        let id = registry.player_buff(&name).ok_or_else(|| {
            ScriptError::ContentError(format!("player buff '{name}' is not defined"))
        })?;
        Ok(PlayerCastEffect::ApplyBuff(id))
    } else if let Some(name) = optional::<String>(table, "remove_buff")? {
        let id = registry.player_buff(&name).ok_or_else(|| {
            ScriptError::ContentError(format!("player buff '{name}' is not defined"))
        })?;
        Ok(PlayerCastEffect::RemoveBuff(id))
    } else {
        Err(ScriptError::ContentError(
            "player-cast skill effect must be one of apply_buff or remove_buff".to_string(),
        ))
    }
}

/// Reads an entity buff definition: `{ effects?, lasting, stack, interrupted_by? }`.
/// Each effect is read as a field effect's is; `interrupted_by` lists interruptions.
fn parse_entity_buff(table: &Table, registry: &ContentRegistry) -> crate::Result<EntityBuffDef> {
    let effects = match optional::<Vec<Value>>(table, "effects")? {
        Some(values) => values
            .into_iter()
            .map(|value| parse_entity_effect_kind(value, registry))
            .collect::<crate::Result<Vec<_>>>()?,
        None => Vec::new(),
    };
    let interrupted_by = match optional::<Vec<String>>(table, "interrupted_by")? {
        Some(names) => names
            .iter()
            .map(|name| content::interruption(name))
            .collect::<crate::Result<Vec<_>>>()?,
        None => Vec::new(),
    };
    Ok(EntityBuffDef {
        effects,
        lasting: parse_lasting(required::<Value>(table, "lasting")?, registry)?,
        stack_rule: content::stack_rule(&required::<String>(table, "stack")?)?,
        interrupted_by,
    })
}

/// Reads a player buff definition: `{ duration?, stack, player_modifiers?,
/// entity_modifiers? }`, `entity_modifiers` a list of entity modifiers (see
/// [`parse_entity_modifiers`]) — at least one modifier list must be present.
fn parse_player_buff(table: &Table, registry: &ContentRegistry) -> crate::Result<PlayerBuffDef> {
    let player_modifiers = match optional::<Vec<Table>>(table, "player_modifiers")? {
        Some(modifiers) => parse_player_modifiers(&modifiers, registry)?,
        None => Vec::new(),
    };
    let entity_modifiers = match optional::<Vec<Table>>(table, "entity_modifiers")? {
        Some(sets) => sets
            .iter()
            .map(|set| parse_entity_modifiers(set, registry))
            .collect::<crate::Result<Vec<_>>>()?,
        None => Vec::new(),
    };
    if player_modifiers.is_empty() && entity_modifiers.is_empty() {
        return Err(ScriptError::ContentError(
            "player buff must declare player_modifiers or entity_modifiers".to_string(),
        ));
    }
    Ok(PlayerBuffDef {
        player_modifiers,
        entity_modifiers,
        duration: optional::<u32>(table, "duration")?,
        stack_rule: content::stack_rule(&required::<String>(table, "stack")?)?,
    })
}

fn parse_entity_modifier_list(
    modifiers: &[Table],
    registry: &ContentRegistry,
) -> crate::Result<Vec<EntityModifier>> {
    modifiers
        .iter()
        .map(|modifier| parse_entity_modifier(modifier, registry))
        .collect()
}

fn parse_player_modifiers(
    modifiers: &[Table],
    registry: &ContentRegistry,
) -> crate::Result<Vec<PlayerModifier>> {
    modifiers
        .iter()
        .map(|modifier| parse_player_modifier(modifier, registry))
        .collect()
}

/// Reads one entity modifier: `{ entity_stat, op, value }`.
fn parse_entity_modifier(
    table: &Table,
    registry: &ContentRegistry,
) -> crate::Result<EntityModifier> {
    if optional::<Value>(table, "player_stat")?.is_some() {
        return Err(ScriptError::ContentError(
            "this modifier list holds entity modifiers; expected entity_stat, found player_stat"
                .to_string(),
        ));
    }
    let name = required::<String>(table, "entity_stat")?;
    let stat = registry
        .entity_stat(&name)
        .ok_or_else(|| ScriptError::ContentError(format!("entity stat '{name}' is not defined")))?;
    let (op, magnitude) = parse_modifier_op_value(table)?;
    Ok(EntityModifier {
        stat,
        op,
        magnitude,
    })
}

/// Reads one player modifier: `{ player_stat, op, value }`.
fn parse_player_modifier(
    table: &Table,
    registry: &ContentRegistry,
) -> crate::Result<PlayerModifier> {
    if optional::<Value>(table, "entity_stat")?.is_some() {
        return Err(ScriptError::ContentError(
            "this modifier list holds player modifiers; expected player_stat, found entity_stat"
                .to_string(),
        ));
    }
    let name = required::<String>(table, "player_stat")?;
    let stat = registry
        .player_stat(&name)
        .ok_or_else(|| ScriptError::ContentError(format!("player stat '{name}' is not defined")))?;
    let (op, magnitude) = parse_modifier_op_value(table)?;
    Ok(PlayerModifier {
        stat,
        op,
        magnitude,
    })
}

/// Reads a modifier's `op` and `value` fields, shared by both modifier kinds.
fn parse_modifier_op_value(table: &Table) -> crate::Result<(ModifierOp, FixedI64)> {
    let op = content::modifier_op(&required::<String>(table, "op")?)?;
    let value = FixedI64::from_str(&required::<String>(table, "value")?)
        .map_err(|error| ScriptError::ContentError(format!("invalid modifier value: {error}")))?;
    Ok((op, value))
}

/// Reads entity modifiers: `{ stats = { ... } }`, modifiers on stats no
/// pool takes its maximum from, or `{ pool_maximums = { ... }, pool_shift =
/// ... }`, modifiers on pool maxima and what moving one does to the pool
/// under it.
fn parse_entity_modifiers(
    table: &Table,
    registry: &ContentRegistry,
) -> crate::Result<EntityModifiers> {
    match (
        optional::<Vec<Table>>(table, "stats")?,
        optional::<Vec<Table>>(table, "pool_maximums")?,
    ) {
        (Some(stats), None) => {
            if optional::<Value>(table, "pool_shift")?.is_some() {
                return Err(ScriptError::ContentError(
                    "a pool_shift goes beside pool_maximums, not stats".to_string(),
                ));
            }
            Ok(EntityModifiers::Stats(parse_entity_modifier_list(
                &stats, registry,
            )?))
        }
        (None, Some(maximums)) => Ok(EntityModifiers::PoolMaximums {
            modifiers: parse_entity_modifier_list(&maximums, registry)?,
            pool_shift: content::pool_shift(&required::<String>(table, "pool_shift")?)?,
        }),
        (Some(_), Some(_)) | (None, None) => Err(ScriptError::ContentError(
            "entity modifiers name exactly one of stats or pool_maximums".to_string(),
        )),
    }
}
