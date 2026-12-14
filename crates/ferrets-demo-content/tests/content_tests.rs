//! The demo content and its maps: they load, validate, and agree with each
//! other.

use std::assert_matches;

use ferrets_bevy::{
    content::{
        area::Area,
        attack::Slain,
        brood::{BroodlingDef, Lingering, OrphanFate},
        build::BuilderAttendance,
        concealment::Concealment,
        cost::Cost,
        coverage::Coverage,
        detection::Detection,
        dying::DeathKind,
        entity_buffs::{Interruption, Lasting},
        entity_effect::EntityEffect,
        entity_modifiers::EntityModifiers,
        entity_stats::EntityStatId,
        entity_type_def::EntityTypeDef,
        field::{FieldAction, FieldDecay, FieldDef, FieldPlacement, FieldSide, FieldWatch},
        kinds::{Kind, Kinds},
        landing::Landing,
        location::Solidity,
        morph::{
            MorphCancel, MorphCourse, MorphPlacement, MorphReason, PoolCarry, RevertCarry,
            ViaInterrupted,
        },
        movement::{MovementDef, Precedence},
        pool::PoolInitial,
        pool_def::PoolId,
        pool_shift::PoolShift,
        price,
        quantity::Quantity,
        registry::ContentRegistry,
        relation::{Relation, Relations},
        requirement::{Bound, Requirement, Threshold},
        resource::Banking,
        rise::{RisePool, RisePoolInitial},
        sight_block::SightBlock,
        skills::{
            Away, CasterParty, Casting, EntityCastEffect, EntityCastTarget, FromCasterTo, Journey,
            OwnerChangeScope, PlayerCastEffect, Reach, Recipient, SkillCaster, SummonAt,
            SummonPlacement, SupplyCap, Whom,
        },
        splash::{SplashDef, SplashShape},
        stand::StandingAct,
        stats::{EntityModifier, ModifierOp},
        targeting,
        terrains::Terrains,
        work::{Attachment, BerthStance, CrewLimit, WorkPresence},
    },
    geometry::{cell_pos::CellPos, cell_size::CellSize, projection::Projection},
    math::{FixedI64, FixedU64, fixed_vec2::FixedVec2},
    nav_grid::{
        layer_mask::LayerMask,
        mover_shape::MoverShape,
        slope::{Direction, Slope},
    },
    simulation::{entity_def, form::Form, map::Map, movement_model::MovementModel},
};
use ferrets_demo_content::maps::{self, skirmish};

#[test]
fn content_loads_and_validates() {
    let registry = ferrets_demo_content::load().expect("demo content loads");

    for name in [
        "gold_mine",
        "tree",
        "peasant",
        "town_hall",
        "farm",
        "training_camp",
        "archer",
        "mortar",
        "medic",
        "peon",
        "great_hall",
        "big_rock",
        "pig_farm",
        "war_camp",
        "grunt",
        "shaman",
        "ship",
        "sea_fortress",
        "gryphon",
        "gryphon_aloft",
        "zeppelin",
        "hatchery",
        "hive_cocoon",
        "hive",
        "larva",
        "egg",
        "drone",
        "tumor",
        "overlord",
        "spawning_pit",
        "swarmling",
        "cocoon",
        "ravager",
        "nexus",
        "probe",
        "pylon",
        "gateway",
        "photon_cannon",
        "zealot",
        "wisp",
        "huntress",
        "tree_of_life",
        "tree_of_life_uprooted",
        "moon_well",
        "ancient_of_war",
        "ancient_of_war_uprooted",
        "ancient_protector",
        "ancient_protector_uprooted",
        "entangled_mine",
        "scv",
        "command_center",
        "command_center_aloft",
        "barracks",
        "barracks_aloft",
        "factory",
        "factory_aloft",
        "comsat_station",
        "tech_lab",
        "supply_depot",
        "refinery",
        "marine",
        "tank",
        "siege_tank",
    ] {
        assert!(registry.entity(name).is_some(), "missing entity '{name}'");
    }
    assert!(registry.has_race("human") && registry.has_race("orc"));
    assert!(registry.has_race("swarm") && registry.has_race("conclave"));
    assert!(registry.has_race("elves") && registry.has_race("terran"));
    assert!(registry.field("creep").is_some() && registry.field("power").is_some());
    assert!(registry.research("siege_tech").is_some());
    assert!(registry.skill("scanner_sweep").is_some());
    for terrain in ["land", "shallow_water", "deep_water"] {
        assert!(registry.has_terrain(terrain), "missing terrain '{terrain}'");
    }
    for domain in ["ground", "land", "amphibious", "naval", "deep_naval", "air"] {
        assert!(
            registry.domain(domain).is_some(),
            "missing domain '{domain}'"
        );
    }
}

#[test]
fn farms_provide_supply_and_units_carry_supply_cost() {
    let registry = ferrets_demo_content::load().expect("demo content loads");

    for name in ["farm", "pig_farm", "supply_depot"] {
        let farm = registry.entity(name).expect("farm is registered");
        assert!(
            farm.base_stat(EntityStatId::SUPPLY_PROVIDED)
                .is_some_and(|provided| provided > FixedU64::ZERO),
            "'{name}' provides supply, or the race has nothing to raise its cap with"
        );
    }

    for name in [
        "peasant", "archer", "peon", "grunt", "shaman", "ship", "scv", "marine", "tank",
    ] {
        let unit = registry.entity(name).expect("unit is registered");
        assert!(
            unit.base_stat(EntityStatId::SUPPLY_COST)
                .is_some_and(|cost| cost > FixedU64::ZERO),
            "'{name}' occupies supply, or farms would gate nothing it does"
        );
    }
}

#[test]
fn worker_presences_are_all_reachable_in_play_and_differ_by_race() {
    let registry = ferrets_demo_content::load().expect("demo content loads");

    let presences = |name: &str| {
        let def = registry.entity(name).expect("worker is registered");
        let carrier = def
            .resource_carrier
            .as_ref()
            .expect("workers carry resources");
        let BuilderAttendance::Crew(building) = def
            .builder
            .as_ref()
            .expect("workers build")
            .attendance()
            .clone()
        else {
            panic!("the old races' workers attend their sites");
        };
        vec![
            building,
            def.repairer
                .as_ref()
                .expect("workers mend")
                .presence()
                .clone(),
            carrier
                .harvest_data("wood")
                .expect("workers chop")
                .presence()
                .clone(),
            carrier
                .harvest_data("gold")
                .expect("workers mine")
                .presence()
                .clone(),
        ]
    };

    let peasant = presences("peasant");
    let peon = presences("peon");

    // Each of these has to be reachable in play, or it can only ever be
    // exercised by the test suite. They are the presences demo content
    // declares, not the whole space `CrewLimit` opened up: no demo worker
    // names a finite crew above one.
    for variant in [
        WorkPresence::Hidden {
            crew: CrewLimit::ONE,
        },
        WorkPresence::Present {
            crew: CrewLimit::ONE,
        },
        WorkPresence::Present {
            crew: CrewLimit::Unlimited,
        },
    ] {
        assert!(
            peasant.contains(&variant) || peon.contains(&variant),
            "no demo worker declares {variant:?}, so it cannot be tried in the game"
        );
    }
    assert!(
        peon.iter()
            .any(|presence| matches!(presence, WorkPresence::Attached(_))),
        "the peon attaches to its site"
    );
    assert_ne!(
        peasant, peon,
        "the two races are meant to attend their work differently"
    );

    // The field races' workers do not attend their sites, each in its own way.
    let builds_as = |name: &str| {
        registry
            .entity(name)
            .and_then(|def| def.builder.as_ref())
            .map(|builder| builder.attendance().clone())
            .expect("the worker builds")
    };
    assert_eq!(builds_as("probe"), BuilderAttendance::Unattended);
    assert_eq!(builds_as("drone"), BuilderAttendance::Consumed);
}

#[test]
fn wisp_banks_where_it_sits_and_elves_store_nothing() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let wisp = registry.entity("wisp").expect("wisp is registered");
    let carrier = wisp.resource_carrier.as_ref().expect("the wisp carries");

    // Alone in a tree it never fells, with any number of others on a mine it
    // drains — and the take goes straight to the stockpile either way.
    let wood = carrier.harvest_data("wood").expect("the wisp draws wood");
    assert_eq!(
        *wood.presence(),
        WorkPresence::Attached(Attachment::new(
            "canopy",
            BerthStance::Orbit {
                radius: fixed("0.3"),
                period: 60,
            },
        ))
    );
    assert_eq!(wood.banking(), Banking::Direct);
    assert_eq!(wood.drain(), 0);
    let gold = carrier.harvest_data("gold").expect("the wisp draws gold");
    assert_eq!(
        *gold.presence(),
        WorkPresence::Attached(Attachment::new(
            "rim",
            BerthStance::Roaming {
                speed: fixed("0.05"),
                dwell: 40,
            },
        ))
    );
    assert_eq!(gold.banking(), Banking::Direct);
    assert_eq!(gold.drain(), gold.capacity());

    // The tree seats one wisp in its canopy; a plain gold mine seats nobody,
    // so gold takes the entangled mine, raised over it: twelve spots round the
    // rim, three a side every half cell, and five wisps at a time on them.
    let tree = registry.entity("tree").expect("tree is registered");
    let canopy = tree.berths.as_ref().unwrap().group("canopy").unwrap();
    assert_eq!((canopy.points().len(), canopy.slots()), (1, 1));
    assert!(registry.entity("gold_mine").unwrap().berths.is_none());
    let entangled = registry
        .entity("entangled_mine")
        .expect("entangled mine is registered");
    assert_eq!(entangled.overbuilds.as_deref(), Some("gold_mine"));
    let rim = entangled.berths.as_ref().unwrap().group("rim").unwrap();
    assert_eq!((rim.points().len(), rim.slots()), (12, 5));
    // Loop order from the north-west, a fifth of a cell in from the edge.
    assert_eq!(
        rim.points()[..3].to_vec(),
        vec![
            berth("0.5", "0.2"),
            berth("1.0", "0.2"),
            berth("1.5", "0.2"),
        ]
    );
    assert_eq!(rim.points()[3], berth("1.8", "0.5"));
    assert!(entangled.resource_source.is_some() && entangled.resource_storage.is_none());

    // So nothing of the elves' stores anything, and the wisp is spent on what
    // it builds.
    for name in [
        "tree_of_life",
        "moon_well",
        "ancient_of_war",
        "ancient_protector",
        "entangled_mine",
    ] {
        let def = registry.entity(name).expect("elf structure is registered");
        assert!(def.resource_storage.is_none(), "'{name}' must not store");
    }
    assert_eq!(
        *wisp.builder.as_ref().expect("the wisp builds").attendance(),
        BuilderAttendance::Consumed
    );
}

#[test]
fn elf_structures_root_and_uproot_as_pairs() {
    let registry = ferrets_demo_content::load().expect("demo content loads");

    // The moon well is the one that stays dug in.
    let well = registry
        .entity("moon_well")
        .expect("moon well is registered");
    assert!(well.morphs.is_empty() && !well.can_move());
    assert!(registry.entity("moon_well_uprooted").is_none());

    for name in ["tree_of_life", "ancient_of_war", "ancient_protector"] {
        let rooted = registry.entity(name).expect("rooted form is registered");
        let uprooted_name = format!("{name}_uprooted");
        let uprooted = registry
            .entity(&uprooted_name)
            .expect("uprooted form is registered");

        // Each names the other; uprooting checks nothing, rooting reserves.
        let [uproot] = rooted.morphs.as_slice() else {
            panic!("'{name}' has exactly one change of form");
        };
        assert_eq!(uproot.into_type(), uprooted_name);
        assert_eq!(uproot.placement(), MorphPlacement::Revalidate);
        let [root] = uprooted.morphs.as_slice() else {
            panic!("'{uprooted_name}' has exactly one change of form");
        };
        assert_eq!(root.into_type(), name);
        assert_eq!(root.placement(), MorphPlacement::Reserve);

        // Same footprint both ways; only the walker moves and bites, only
        // the rooted form produces, and both count as buildings.
        assert_eq!(
            rooted.location.unwrap().size(),
            uprooted.location.unwrap().size()
        );
        assert!(!rooted.can_move() && uprooted.can_move());
        assert!(uprooted.attack.is_some(), "'{uprooted_name}' bites");
        assert!(
            uprooted.trainer.is_none() && uprooted.researcher.is_none(),
            "'{uprooted_name}' produces nothing"
        );
        assert!(rooted.tags.contains("building") && uprooted.tags.contains("building"));
        assert_eq!(
            rooted.base_stat(EntityStatId::SUPPLY_PROVIDED),
            uprooted.base_stat(EntityStatId::SUPPLY_PROVIDED),
            "'{name}' feeds the army walking or rooted"
        );
        // Nothing of the elves' takes root on another race's ground.
        assert!(
            forbids(&registry, rooted, "creep") && forbids(&registry, rooted, "blight"),
            "'{name}' takes root on creep or on blight"
        );
    }

    // The moon well never moves, so its own rule is the only one it has; the
    // entangled mine is the one elf structure raised on creep, over a mine the
    // swarm has covered.
    let moon_well = registry
        .entity("moon_well")
        .expect("moon well is registered");
    assert!(
        moon_well.morphs.is_empty()
            && forbids(&registry, moon_well, "creep")
            && forbids(&registry, moon_well, "blight")
    );
    let entangled = registry
        .entity("entangled_mine")
        .expect("entangled mine is registered");
    assert!(!forbids(&registry, entangled, "creep") && !forbids(&registry, entangled, "blight"));
}

#[test]
fn swarm_structures_are_built_by_drone_they_consume() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let drone = registry.entity("drone").expect("drone is registered");
    let builder = drone.builder.as_ref().expect("the drone builds");

    // A drone is consumed by its site, and nothing of the swarm's mends: a hurt
    // structure stays hurt. Structures keep ordinary build terms.
    assert_eq!(*builder.attendance(), BuilderAttendance::Consumed);
    for name in [
        "drone",
        "swarmling",
        "overlord",
        "hatchery",
        "hive_cocoon",
        "hive",
        "tumor",
        "spawning_pit",
    ] {
        let def = registry.entity(name).expect("swarm type is registered");
        assert!(def.repairer.is_none(), "'{name}' must not repair");
    }
    for name in ["hatchery", "tumor", "spawning_pit"] {
        assert!(builder.can_build(name), "the drone builds '{name}'");
        let structure = registry
            .entity(name)
            .expect("swarm structure is registered");
        assert!(
            structure.rise.is_some() && !structure.price.is_empty(),
            "'{name}' is built and priced like any other structure"
        );
    }
    assert!(
        drone.morphs.is_empty(),
        "a drone changes into nothing; it is consumed"
    );
}

#[test]
fn hatchery_breeds_larvae_that_grow_into_drones_swarmlings_overlords_and_tuskers() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let hatchery = registry.entity("hatchery").expect("hatchery is registered");
    let brood = hatchery.breeder.as_ref().expect("the hatchery breeds");
    assert_eq!(brood.breeds(), "larva");
    assert_eq!(brood.period(), Quantity::from(220));
    assert_eq!(brood.limit(), 3);
    assert_eq!(brood.initial(), 1);
    assert_eq!(
        brood.orphans(),
        OrphanFate::Linger(Lingering::Reseat { distance: 4 })
    );
    assert!(
        hatchery.trainer.is_none(),
        "the hatchery trains nothing: its larvae are its production"
    );
    // Five points along the hall's southern foot, one row outside the
    // footprint, four of them seated at once.
    let group = hatchery
        .berths
        .as_ref()
        .and_then(|berths| berths.group("brood"))
        .expect("the hatchery offers the brood group");
    assert_eq!(group.points().len(), 5);
    assert_eq!(group.slots(), 4);
    assert!(
        group
            .points()
            .iter()
            .all(|point| point.y == signed_cells("3.5"))
    );
    let larva = registry.entity("larva").expect("larva is registered");
    assert_eq!(
        larva.location.map(|location| location.solidity()),
        Some(Solidity::Passable)
    );
    assert!(!larva.can_move(), "a larva is never ordered about");
    // The overlord is the swarm's headroom: a flying two-by-two that needs no
    // creep, so it takes no supply and withers nowhere.
    let overlord = registry.entity("overlord").expect("overlord is registered");
    assert_eq!(
        overlord.location.map(|location| location.size()),
        Some(CellSize::new(2, 2))
    );
    assert!(overlord.can_move(), "an overlord flies");
    assert_eq!(
        overlord.base_stat(EntityStatId::SUPPLY_PROVIDED),
        Some(FixedU64::from_num(6))
    );
    assert!(overlord.base_stat(EntityStatId::SUPPLY_COST).is_none());
    assert!(overlord.field_effects.is_empty());
    let attachment = larva
        .broodling
        .as_ref()
        .map(BroodlingDef::attachment)
        .expect("the larva sits in its hall's berths");
    assert_eq!(attachment.berths(), "brood");
    // Off creep a larva loses its whole pool within a second (20 ticks): the
    // drain its health pool carries is what the fold moves.
    assert!(larva.base_stat(EntityStatId::HEALTH_DRAIN).is_some());
    let max_health = larva
        .base_stat(EntityStatId::MAX_HEALTH)
        .expect("a larva has health");
    let drain = larva
        .field_effects
        .iter()
        .flat_map(|effect| effect.on(FieldSide::Outside))
        .find_map(|effect| match effect {
            EntityEffect::Modifiers(modifiers) => modifiers
                .modifiers()
                .iter()
                .find(|modifier| modifier.stat == EntityStatId::HEALTH_DRAIN)
                .map(|modifier| modifier.magnitude),
            EntityEffect::Disable | EntityEffect::Conceal => None,
        })
        .expect("a larva drains off creep");
    // 1.25 a tick over the 20 ticks of a second is the whole pool of 25.
    assert_eq!(drain, signed_cells("1.25"));
    assert_eq!(max_health, FixedU64::from_num(25));
    let [drone, swarmling, overlord, tusker] = larva.morphs.as_slice() else {
        panic!("the larva grows into exactly four things");
    };
    assert_eq!(drone.into_type(), "drone");
    assert_eq!(
        drone.course(),
        &MorphCourse::via(
            "egg",
            [(PoolId::HEALTH, PoolCarry::Full)],
            ViaInterrupted::reverts([(PoolId::HEALTH, RevertCarry::Restore)])
        )
    );
    assert_eq!(drone.placement(), MorphPlacement::Nearby);
    assert_eq!(drone.reason(), MorphReason::Production);
    assert_eq!(swarmling.into_type(), "swarmling");
    assert!(
        swarmling
            .requires()
            .contains(&Requirement::EntityType("spawning_pit".to_string()))
    );
    assert_eq!(overlord.into_type(), "overlord");
    assert_eq!(tusker.into_type(), "tusker");
    assert!(
        tusker
            .requires()
            .contains(&Requirement::EntityType("tusker_cavern".to_string()))
    );
    // Every growth passes through the egg and counts as production.
    assert!(larva.morphs.iter().all(|transition| {
        transition.via_type() == Some("egg") && transition.reason() == MorphReason::Production
    }));
    let pit = registry
        .entity("spawning_pit")
        .expect("spawning_pit is registered");
    assert!(pit.trainer.is_none(), "the pit only unlocks the swarmling");
    // The egg stands solid on the ground it is laid on.
    let egg = registry.entity("egg").expect("egg is registered");
    assert_eq!(
        egg.location.map(|location| location.solidity()),
        Some(Solidity::Solid)
    );
    assert!(!egg.can_move() && !egg.can_attack());
}

#[test]
fn hatchery_grows_into_hive_inside_cocoon_that_carries_its_brood() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let hatchery = registry.entity("hatchery").expect("hatchery is registered");
    let [growth] = hatchery.morphs.as_slice() else {
        panic!("the hatchery grows into exactly one thing");
    };
    assert_eq!(growth.into_type(), "hive");
    assert_eq!(growth.via_type(), Some("hive_cocoon"));
    assert_eq!(growth.reason(), MorphReason::Change);
    assert!(
        growth
            .requires()
            .contains(&Requirement::EntityType("spawning_pit".to_string()))
    );

    // The cocoon offers the same brood berths, so the larvae ride across in
    // them, on creep it keeps spreading; it breeds none on the way.
    let cocoon = registry
        .entity("hive_cocoon")
        .expect("hive_cocoon is registered");
    assert!(
        cocoon
            .berths
            .as_ref()
            .and_then(|berths| berths.group("brood"))
            .is_some()
    );
    assert!(cocoon.breeder.is_none());
    assert!(!cocoon.field_sources.is_empty());

    let hive = registry.entity("hive").expect("hive is registered");
    let brood = hive.breeder.as_ref().expect("the hive breeds");
    assert_eq!(brood.period(), Quantity::from(180));
    assert_eq!(brood.initial(), 2);
    assert_eq!(
        brood.orphans(),
        OrphanFate::Linger(Lingering::Reseat { distance: 4 })
    );
    assert!(
        hive.morphs.is_empty() && !produced(&registry, "hive"),
        "the hive is only ever grown from a hatchery"
    );
    // Nothing raises a hive, so it carries what a hatchery cost plus the
    // growth's own price, over both spans: 400 gold and 200 ticks raising the
    // hatchery, 150 gold, 100 wood and 200 ticks growing out of it.
    assert_eq!(hive.price, price::from([("gold", 550), ("wood", 100)]));
    assert_eq!(hive.rise_time(), Some(400));
    let drone = registry.entity("drone").expect("drone is registered");
    let builder = drone.builder.as_ref().expect("the drone builds");
    assert!(!builder.can_build("hive"));

    // Every swarm structure but the halls stands on creep; the pit, once
    // built, withers off it, the tumor spreads its own, and a hall spreads the creep and
    // needs none under it.
    for name in ["tumor", "spawning_pit"] {
        let def = registry
            .entity(name)
            .expect("swarm structure is registered");
        assert!(!def.field_placement.is_empty(), "'{name}' stands on creep");
    }
    let pit = registry
        .entity("spawning_pit")
        .expect("spawning_pit is registered");
    let [withers] = pit.field_effects.as_slice() else {
        panic!("the pit withers off creep, and nothing else");
    };
    assert_eq!(
        withers.holds_while(),
        Some(&Requirement::Risen),
        "the pit withers only once risen"
    );
    for name in ["hatchery", "hive_cocoon", "hive"] {
        let def = registry.entity(name).expect("swarm hall is registered");
        assert!(def.field_placement.is_empty(), "'{name}' needs no creep");
        assert!(!def.field_sources.is_empty(), "'{name}' spreads creep");
    }
}

#[test]
fn killed_swarm_structures_burst_into_hatchlings_that_expire() {
    let registry = ferrets_demo_content::load().expect("demo content loads");

    // Spawn nobody pays for and nobody keeps: four hundred ticks at twenty a
    // second is twenty seconds of a unit, and then it is gone.
    let hatchling = registry
        .entity("hatchling")
        .expect("hatchling is registered");
    assert_eq!(
        hatchling.base_stat_as_u32(EntityStatId::LIFETIME),
        Some(400)
    );
    assert!(
        hatchling.price.is_empty() && hatchling.train_time.is_none(),
        "spawn is left by a death, never bought"
    );
    assert_eq!(
        hatchling.base_stat_as_u32(EntityStatId::SUPPLY_COST),
        None,
        "spawn feeds off nothing"
    );
    assert!(
        hatchling
            .dying
            .as_ref()
            .expect("spawn takes a moment to fall")
            .leaves()
            .is_empty(),
        "spawn leaves no body of its own"
    );

    // Every structure with life growing inside it spills two, and only when
    // something kills it.
    for name in ["hatchery", "hive_cocoon", "hive", "spawning_pit"] {
        let def = registry
            .entity(name)
            .expect("swarm structure is registered");
        let [burst] = def
            .dying
            .as_ref()
            .expect("swarm structure takes a moment to fall")
            .leaves()
        else {
            panic!("'{name}' hands on exactly one kind of spawn");
        };
        assert_eq!(burst.entity_type(), "hatchling");
        assert_eq!(burst.count(), 2);
        assert!(
            burst.left_by(DeathKind::Killed)
                && !burst.left_by(DeathKind::Canceled)
                && !burst.left_by(DeathKind::Decayed),
            "'{name}' spills only what is killed out of it"
        );
    }
}

#[test]
fn swarmling_grows_into_ravager_inside_cocoon() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let swarmling = registry
        .entity("swarmling")
        .expect("swarmling is registered");
    // Growing into a ravager is the first of its changes of form; growing
    // into a burster and digging in are the others.
    let [growth, _burster, _burrow] = swarmling.morphs.as_slice() else {
        panic!("the swarmling has exactly three changes of form");
    };

    assert_eq!(growth.into_type(), "ravager");
    assert_eq!(growth.via_type(), Some("cocoon"));
    assert_eq!(growth.cancel(), MorphCancel::Refundable);
    assert!(
        growth
            .requires()
            .contains(&Requirement::EntityType("hive".to_string()))
    );
    assert!(
        growth
            .costs()
            .iter()
            .any(|cost| matches!(cost, Cost::Resources(_))),
        "growing costs the stockpile"
    );

    // The cocoon is helpless and the ravager is not.
    let cocoon = registry.entity("cocoon").expect("cocoon is registered");
    assert!(!cocoon.can_move() && !cocoon.can_attack());
    let ravager = registry.entity("ravager").expect("ravager is registered");
    assert!(ravager.can_move() && ravager.can_attack());
}

#[test]
fn swarmling_grows_into_burster_once_acid_nest_stands() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let swarmling = registry
        .entity("swarmling")
        .expect("swarmling is registered");
    let growth = swarmling
        .morphs
        .iter()
        .find(|transition| transition.into_type() == "burster")
        .expect("a swarmling grows into a burster");
    assert_eq!(growth.via_type(), Some("cocoon"));
    assert!(
        growth
            .requires()
            .contains(&Requirement::EntityType("acid_nest".to_string()))
    );
    let nest = registry
        .entity("acid_nest")
        .expect("acid_nest is registered");
    assert_eq!(
        nest.requires,
        [Requirement::EntityType("spawning_pit".to_string())]
    );

    // Drawn one cell wide on a body of radius 1: max(1, ⌈2 × 1⌉) = 2 cells a
    // side on a continuous map.
    let burster = registry.entity("burster").expect("burster is registered");
    assert_eq!(
        burster.location.map(|location| location.size()),
        Some(CellSize::ONE)
    );
    assert_eq!(
        burster.location.and_then(|location| location.radius()),
        Some(FixedU64::ONE)
    );
}

#[test]
fn larva_grows_into_tusker_once_tusker_cavern_stands() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let cavern = registry
        .entity("tusker_cavern")
        .expect("tusker_cavern is registered");
    assert_eq!(
        cavern.requires,
        [Requirement::EntityType("hive".to_string())]
    );

    // Drawn three cells wide on a body of radius 0.5: max(1, ⌈2 × 0.5⌉) = 1
    // cell on a continuous map.
    let tusker = registry.entity("tusker").expect("tusker is registered");
    assert_eq!(
        tusker.location.map(|location| location.size()),
        Some(CellSize::new(3, 3))
    );
    assert_eq!(
        tusker.location.and_then(|location| location.radius()),
        Some(fixed("0.5"))
    );
}

#[test]
fn ground_levels_block_ground_sight_alone() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let ground = registry
        .layer(maps::GROUND)
        .expect("ground layer is registered");
    let air = registry.layer(maps::AIR).expect("air layer is registered");

    assert_eq!(
        registry.layer_def(ground).relief_blocks(),
        LayerMask::from(ground)
    );
    assert_eq!(registry.layer_def(air).relief_blocks(), LayerMask::EMPTY);
}

#[test]
fn standing_stones_block_sight_and_huntress_sees_one_level_up() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let blocks_sight = |name: &str| {
        registry
            .entity(name)
            .expect("the type is registered")
            .blocks_sight
    };

    assert_eq!(
        blocks_sight("standing_stone"),
        Some(SightBlock::new(2, Relations::EVERY))
    );
    // Groves leave the view open, so the map stays easy to read.
    assert_eq!(blocks_sight("tree"), None);
    // A level up: onto a plateau, short of a stone's top.
    let huntress = registry.entity("huntress").expect("huntress is registered");
    assert_eq!(
        huntress.base_stat(EntityStatId::SEES_UP),
        Some(FixedU64::ONE)
    );
}

#[test]
fn standing_stones_stand_on_land_map_places_them_on() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let data = skirmish::data(Projection::Isometric, MovementModel::Cell);
    let live = Map::from_data(&data, &registry);

    let stones: Vec<_> = data
        .placements()
        .iter()
        .filter(|placement| placement.type_name == "standing_stone")
        .collect();
    // The rivers cross at (48, 48): a stone stands in each quarter they
    // leave.
    let quadrants: std::collections::BTreeSet<(bool, bool)> = stones
        .iter()
        .map(|stone| (stone.cell.0 < 48, stone.cell.1 < 48))
        .collect();
    assert_eq!(stones.len(), 4);
    assert_eq!(quadrants.len(), 4, "one stone a quadrant");
    for stone in stones {
        let anchor = CellPos::new(stone.cell.0, stone.cell.1);
        assert!(
            live.nav_grid()
                .fits(anchor, shape_of(&registry, &live, "standing_stone")),
            "the stone at ({}, {}) stands on open land",
            anchor.x,
            anchor.y
        );
    }
}

#[test]
fn smoke_blocks_everyone_and_fog_cloud_blinds_enemies_alone() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let ground = registry
        .layer(maps::GROUND)
        .expect("ground layer is registered");
    let air = registry.layer(maps::AIR).expect("air layer is registered");
    let field =
        |name: &str| registry.field_def(registry.field(name).expect("the field is registered"));

    let smoke = field("smoke");
    assert_eq!(smoke.spreads_on(), LayerMask::from(ground));
    assert_eq!(smoke.watches(), None);
    assert_eq!(
        smoke.blocks_sight(),
        Some(SightBlock::new(1, Relations::EVERY))
    );
    let fog_cloud = field("fog_cloud");
    assert_eq!(fog_cloud.spreads_on(), ground | air);
    assert_eq!(
        fog_cloud.watches(),
        Some(FieldWatch::new(Relations::FRIENDLY))
    );
    assert_eq!(
        fog_cloud.blocks_sight(),
        Some(SightBlock::new(2, Relation::Enemy.into()))
    );

    // The marine throws the smoke and the shaman calls the fog.
    for (caster, skill) in [("marine", "smoke_grenade"), ("shaman", "fog_cloud")] {
        let skill = registry.skill(skill).expect("the skill is registered");
        assert!(
            registry
                .entity(caster)
                .expect("the caster is registered")
                .skills
                .contains(&skill),
            "{caster} carries it"
        );
    }
}

#[test]
fn swarm_and_undead_ground_spreads_on_ground_alone() {
    // Creep and blight are ground for walkers to stand and build on; what
    // flies over them answers to neither. Power, the veil and true sight are
    // for whatever stands or flies in them.
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let ground = registry
        .layer(maps::GROUND)
        .expect("ground layer is registered");
    let air = registry.layer(maps::AIR).expect("air layer is registered");
    let spreads_on = |name: &str| {
        let field = registry.field(name).expect("the field is registered");
        registry.field_def(field).spreads_on()
    };

    for name in ["creep", "blight"] {
        assert_eq!(spreads_on(name), LayerMask::from(ground), "{name}");
    }
    for name in ["power", "veil", "true_sight"] {
        assert_eq!(spreads_on(name), ground | air, "{name}");
    }
}

#[test]
fn blight_stays_once_nothing_sustains_it() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let blight = registry
        .field("blight")
        .expect("blight field is registered");

    assert_eq!(registry.field_def(blight).decay(), FieldDecay::Never);
}

#[test]
fn creep_watches_for_its_spreader_and_power_does_not() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let creep = registry.field("creep").expect("creep field is registered");
    let power = registry.field("power").expect("power field is registered");

    assert_eq!(
        registry.field_def(creep).watches(),
        Some(FieldWatch::new(Relation::Own.into()))
    );
    assert_eq!(registry.field_def(power).watches(), None);
    // The tumor leaves the watching to its creep.
    let tumor = registry.entity("tumor").expect("tumor is registered");
    assert_eq!(
        tumor.base_stat(EntityStatId::SIGHT_RANGE),
        Some(FixedU64::ONE)
    );
}

#[test]
fn conclave_probe_places_sites_and_nexus_projects_power() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let power = registry.field("power").expect("power field is registered");

    let probe = registry.entity("probe").expect("probe is registered");
    assert_eq!(
        probe
            .builder
            .as_ref()
            .map(|builder| builder.attendance().clone()),
        Some(BuilderAttendance::Unattended)
    );
    assert!(probe.repairer.is_none(), "the probe must not repair");

    // Both the nexus and the pylon power the ground around them, so the first
    // gateway needs no pylon before it.
    for name in ["nexus", "pylon"] {
        let def = registry
            .entity(name)
            .expect("conclave structure is registered");
        assert!(
            def.field_sources
                .iter()
                .any(|source| { source.field() == power }),
            "'{name}' projects power"
        );
    }

    // A powered structure needs power under its whole footprint, not just its
    // anchor.
    for name in ["gateway", "photon_cannon"] {
        let def = registry
            .entity(name)
            .expect("conclave structure is registered");
        assert!(
            def.field_placement.iter().any(|rule| matches!(
                rule,
                FieldPlacement::Requires { field, coverage: Coverage::Every, .. }
                    if *field == power
            )),
            "'{name}' needs power under its whole footprint"
        );
    }

    // A pylon that comes to stand burns away creep nothing sustains around it.
    let creep = registry.field("creep").expect("creep field is registered");
    let pylon = registry.entity("pylon").expect("pylon is registered");
    assert!(pylon.on_stand.iter().any(|act| matches!(
        act,
        StandingAct::Field { field, action: FieldAction::Clear, .. } if *field == creep
    )));
}

#[test]
fn war_drums_rallies_owned_units_for_stockpile_price() {
    let registry = ferrets_demo_content::load().expect("demo content loads");

    let war_drums = registry
        .skill("war_drums")
        .expect("war_drums is registered");
    let def = registry
        .skill_def(war_drums)
        .expect("handle came from this registry");
    let SkillCaster::Player { price, effect } = &def.caster else {
        panic!("war_drums is a player cast");
    };
    let PlayerCastEffect::ApplyBuff(buff) = effect else {
        panic!("the rallying call applies a buff");
    };
    let buff = registry.player_buff_def(*buff);
    assert!(
        buff.entity_modifiers
            .iter()
            .flat_map(|modifiers| modifiers.modifiers())
            .any(|modifier| modifier.stat == EntityStatId::SPEED),
        "the rallying call moves the army's speed, or casting it changes nothing visible"
    );
    assert!(
        price.contains_key("gold"),
        "the cast is paid from the stockpile, or it costs the player nothing"
    );
}

#[test]
fn grunt_and_shaman_carry_their_abilities() {
    let registry = ferrets_demo_content::load().expect("demo content loads");

    let blood_rite = registry
        .skill("blood_rite")
        .expect("blood_rite is registered");
    let grunt = registry.entity("grunt").expect("grunt is registered");
    assert!(
        grunt.skills.contains(&blood_rite),
        "the grunt carries blood_rite, or the health-cost arm has no demo button"
    );

    let second_wind = registry
        .skill("second_wind")
        .expect("second_wind is registered");
    let shaman = registry.entity("shaman").expect("shaman is registered");
    assert!(
        shaman.skills.contains(&second_wind),
        "the shaman carries second_wind, or the mend has no caster"
    );
    let def = registry
        .skill_def(second_wind)
        .expect("handle came from this registry");
    let SkillCaster::Entity { effect, .. } = &def.caster else {
        panic!("a shaman casts it, not the player");
    };
    // It mends a clicked ally, or the shaman could only heal itself; and the
    // living only: a shaman cannot patch a wall.
    assert_eq!(
        effect.target(),
        EntityCastTarget::Standing {
            whom: &Whom {
                relations: Relations::FRIENDLY,
                kinds: Kinds::tags(["biological"]),
            },
            reach: Reach::Wherever,
        }
    );
}

#[test]
fn map_builds_against_content_with_sea_lake_rivers_and_levels() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let live = Map::from_data(
        &skirmish::data(Projection::Isometric, MovementModel::Cell),
        &registry,
    );
    let grid = live.nav_grid();
    let ground = registry
        .layer("ground")
        .expect("the demo registers a ground");
    let terrain = |x, y| grid.terrain(CellPos::new(x, y));
    let level = |x, y| grid.level(ground, CellPos::new(x, y));

    // The sea along the top-left: deep down to row 9, a shallow coast on rows
    // 10 and 11, land from row 12.
    assert_eq!(terrain(10, 5), registry.terrain("deep_water"), "the sea");
    assert_eq!(
        terrain(10, 10),
        registry.terrain("shallow_water"),
        "its coast"
    );
    assert_eq!(terrain(10, 12), registry.terrain("land"), "the shore");
    // The rivers meet in the lake: deep water at its middle, a shallow rim
    // around it. (52, 40) lies 4 across and 8 up from the middle, off the
    // rivers: 4² + 8² = 80, past the deep water's 49 and within the lake's 81.
    assert_eq!(
        terrain(48, 48),
        registry.terrain("deep_water"),
        "the lake's middle"
    );
    assert_eq!(
        terrain(52, 40),
        registry.terrain("shallow_water"),
        "the lake's rim"
    );
    // Two across the vertical arm's axis, a bank the river makes shallow;
    // 2² + 3² = 13 from the lake's middle, within its deep water's 49: the
    // deeper wins.
    assert_eq!(terrain(46, 45), registry.terrain("deep_water"));
    // Low ground at 1, the east plateau at 2, the mountain on it at 3, and
    // the low half of its west ramp rising east onto it.
    assert_eq!(level(10, 30), Some(1));
    assert_eq!(level(58, 24), Some(2));
    assert_eq!(level(64, 29), Some(3));
    assert_eq!(level(55, 29), Some(1));
    assert_eq!(
        grid.slope(ground, CellPos::new(55, 29)),
        Some(Slope::Ramp(Direction::East))
    );
    // The south ramp onto the east plateau, two wide and four long rising
    // north: its lower half on low ground, its upper half on the plateau.
    for y in 36..=39 {
        assert_eq!(
            grid.slope(ground, CellPos::new(62, y)),
            Some(Slope::Ramp(Direction::North))
        );
    }
    assert_eq!(
        [level(62, 39), level(62, 38), level(62, 37), level(62, 36)],
        [Some(1), Some(1), Some(2), Some(2)]
    );
    // Beside the ramp the cliff goes on, its low and high edge rising east,
    // and turns at the plateau's corner, rising southeast.
    assert_eq!(
        [
            grid.slope(ground, CellPos::new(55, 27)),
            grid.slope(ground, CellPos::new(56, 27))
        ],
        [Some(Slope::Cliff(Direction::East)); 2]
    );
    assert_eq!(
        [
            grid.slope(ground, CellPos::new(55, 21)),
            grid.slope(ground, CellPos::new(56, 22))
        ],
        [Some(Slope::Cliff(Direction::SouthEast)); 2]
    );
    // The mesa at 3, straight up from low ground at 1.
    assert_eq!([level(11, 37), level(12, 37)], [Some(1), Some(3)]);
    assert_eq!(
        [
            grid.slope(ground, CellPos::new(11, 37)),
            grid.slope(ground, CellPos::new(12, 37))
        ],
        [Some(Slope::Cliff(Direction::East)); 2]
    );
}

#[test]
fn cliff_bands_ring_plateaus_mountain_and_mesa() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let live = Map::from_data(
        &skirmish::data(Projection::Isometric, MovementModel::Cell),
        &registry,
    );
    let grid = live.nav_grid();
    let ground = registry
        .layer("ground")
        .expect("the demo registers a ground");

    // A cliff cell has a neighbor at another level, and no walker stands on it.
    let walker = shape_of(&registry, &live, "grunt");
    let mut cliffs = 0;
    for y in 0..96 {
        for x in 0..96 {
            let cell = CellPos::new(x, y);
            let Some(Slope::Cliff(_)) = grid.slope(ground, cell) else {
                continue;
            };
            cliffs += 1;
            let off = (-1..=1)
                .flat_map(|dy| (-1..=1).map(move |dx| (dx, dy)))
                .any(|(dx, dy)| {
                    x.checked_add_signed(dx)
                        .zip(y.checked_add_signed(dy))
                        .and_then(|(nx, ny)| grid.level(ground, CellPos::new(nx, ny)))
                        .is_some_and(|level| Some(level) != grid.level(ground, cell))
                });
            assert!(off, "the cliff at {cell:?} borders no other level");
            assert!(!grid.cell_fits(cell, walker), "a walker stands on {cell:?}");
        }
    }
    // Each 16×16 plateau's band is its outer ring of 4 × 16 + 4 = 68 low
    // cells and inner ring of 4 × 15 = 60 high ones, less its ramps' cells
    // on them: the east plateau's 3 + 3 and 2 + 2 leave 118, the west's
    // 3 + 3 and 3 + 3 leave 116. The 5×5 mountain's is 4 × 5 + 4 = 24 low
    // and 4 × 4 = 16 high, 40; the 4×4 mesa's 4 × 4 + 4 = 20 low and
    // 4 × 3 = 12 high, 32. 118 + 116 + 40 + 32 = 306.
    assert_eq!(cliffs, 306);
}

#[test]
fn soldiers_and_walkers_wade_rim_and_ships_keep_off_land() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let live = Map::from_data(
        &skirmish::data(Projection::Isometric, MovementModel::Cell),
        &registry,
    );
    let fits = |name: &str, x, y| {
        live.nav_grid()
            .fits(CellPos::new(x, y), shape_of(&registry, &live, name))
    };
    let (deep, rim, land) = ((10, 5), (10, 10), (10, 30));

    assert!(fits("grunt", rim.0, rim.1) && fits("grunt", land.0, land.1));
    assert!(!fits("grunt", deep.0, deep.1), "a soldier does not swim");
    assert!(fits("naga", deep.0, deep.1) && fits("naga", land.0, land.1));
    assert!(fits("ship", deep.0, deep.1) && fits("ship", rim.0, rim.1));
    assert!(!fits("ship", land.0, land.1), "a ship keeps off land");
    assert!(
        !fits("farm", rim.0, rim.1),
        "nothing is built in the shallows"
    );
    // An uprooted ancient walks the ground domain and wades: its 3×3 at the
    // rim covers coast rows 10 and 11 and the shore on row 12, where its rooted
    // form, on land alone, is refused. The stilt walker's 2×2 there stands in
    // the coast alone, and not in the deep sea.
    assert!(fits("tree_of_life_uprooted", rim.0, rim.1));
    assert!(
        !fits("tree_of_life", rim.0, rim.1),
        "a rooted ancient keeps to land"
    );
    assert!(fits("stilt_walker", rim.0, rim.1));
    assert!(
        !fits("stilt_walker", deep.0, deep.1),
        "a stilt walker does not swim"
    );
}

//
// ─── Air layer ─────────────────────────────────────────────────────────────────
//

#[test]
fn fliers_are_in_air_and_occupy_it_alone() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let air = registry.layer(maps::AIR).expect("air layer is registered");

    for flier in [
        "gryphon_aloft",
        "zeppelin",
        "command_center_aloft",
        "barracks_aloft",
        "factory_aloft",
    ] {
        let location = registry
            .entity(flier)
            .and_then(|def| def.location)
            .expect("the flier has a location");
        let occupied = location.occupies();

        assert_eq!(registry.domain_def(location.domain()).layer(), air);
        assert!(
            occupied == *air,
            "'{flier}' occupies {occupied} rather than the air layer alone, so surface \
             occupancy would block it"
        );
    }
}

#[test]
fn only_naga_crosses_river_off_its_fords() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let live = Map::from_data(
        &skirmish::data(Projection::Isometric, MovementModel::Cell),
        &registry,
    );
    let fits = |name: &str, x, y| {
        live.nav_grid()
            .fits(CellPos::new(x, y), shape_of(&registry, &live, name))
    };
    // The vertical arm at row 30: banks at columns 46 and 50 either side of
    // the deep water, 47 to 49 about the axis, 48; row 19 is on the near ford.
    let (bank, deep, ford) = ((46, 30), (48, 30), (48, 19));

    assert!(fits("grunt", bank.0, bank.1), "a soldier wades the bank");
    assert!(fits("grunt", ford.0, ford.1), "the ford is land");

    // Of everything that moves in the ground layer over land, the naga alone
    // swims the deep water on the axis.
    let ground = registry
        .layer(maps::GROUND)
        .expect("ground layer is registered");
    let land = registry.terrain("land").expect("land is registered");
    for def in registry.entities().filter(|def| def.can_move()) {
        let domain = registry.domain_def(
            def.location
                .expect("a type that moves has a location")
                .domain(),
        );
        if domain.layer() == ground && domain.terrains().mask(&registry).meets(land.into()) {
            assert_eq!(
                fits(&def.name, deep.0, deep.1),
                def.name == "naga",
                "'{}' over the river's deep water",
                def.name
            );
        }
    }
}

#[test]
fn river_channel_runs_into_lake_deep_water() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let live = Map::from_data(
        &skirmish::data(Projection::Isometric, MovementModel::Cell),
        &registry,
    );
    let deep = registry.terrain("deep_water");

    // Down the vertical arm's axis from the north edge to the lake's middle,
    // past the near ford at rows 17..=21: every cell is deep water, the
    // lake's shallow rim included: rows 39 and 40 on the axis, 9 and 8 cells
    // out, whose 81 and 64 lie past the deep water's 49.
    for y in (0..17).chain(22..=48) {
        assert_eq!(
            live.nav_grid().terrain(CellPos::new(48, y)),
            deep,
            "(48, {y}) breaks the channel"
        );
    }
}

#[test]
fn river_runs_three_deep_between_shallow_banks_and_fords_five_across() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let live = Map::from_data(
        &skirmish::data(Projection::Isometric, MovementModel::Cell),
        &registry,
    );
    let terrain = |x, y| live.nav_grid().terrain(CellPos::new(x, y));
    let (land, shallow, deep) = (
        registry.terrain("land"),
        registry.terrain("shallow_water"),
        registry.terrain("deep_water"),
    );

    // Across the vertical arm at row 30, off its fords: deep one cell either
    // side of the axis at 48 (47..=49), a shallow bank one cell beyond each
    // (46 and 50), land past them.
    let across = [land, shallow, deep, deep, deep, shallow, land];
    for (x, expected) in (45..=51).zip(across) {
        assert_eq!(terrain(x, 30), expected, "({x}, 30)");
    }
    // The near ford at row 19: shallow over the deep water and the banks
    // alike, 46..=50.
    let ford = [land, shallow, shallow, shallow, shallow, shallow, land];
    for (x, expected) in (45..=51).zip(ford) {
        assert_eq!(terrain(x, 19), expected, "({x}, 19)");
    }
}

#[test]
fn fliers_are_over_land_and_water_alike() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let live = Map::from_data(
        &skirmish::data(Projection::Isometric, MovementModel::Cell),
        &registry,
    );
    let zeppelin = shape_of(&registry, &live, "zeppelin");

    // Deep water refuses walkers, land refuses ships, and the air domain is
    // over both: this is the whole of what the air buys.
    for cell in [CellPos::new(47, 47), CellPos::new(1, 1)] {
        assert!(
            live.nav_grid().fits(cell, zeppelin),
            "the zeppelin is refused at ({}, {})",
            cell.x,
            cell.y
        );
    }
}

#[test]
fn only_tall_fortress_occupies_air() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let air = registry.layer(maps::AIR).expect("air layer is registered");

    // Exactly one standing thing is tall enough to be in a flier's way. If more
    // ever are, the air layer stops being mostly open and every flight across
    // the map changes character, which is worth having to say deliberately.
    let tall: Vec<&str> = registry
        .entities()
        .filter(|def| !def.can_move())
        .filter(|def| {
            def.location
                .is_some_and(|location| location.occupies() & air != 0)
        })
        .map(|def| def.name.as_str())
        .collect();

    assert_eq!(tall, ["sea_fortress"]);
}

#[test]
fn missile_rack_bursts_in_air_sparing_its_side() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let air = registry.layer(maps::AIR).expect("air layer is registered");
    let rack = registry
        .turret("missile_rack")
        .expect("the rack is defined");

    assert_eq!(
        registry.turret_def(rack).weapon().splash(),
        Some(&SplashDef::new(
            SplashShape::Circular,
            (Area::Around(Quantity::from(1)), fixed("0.5")),
            Vec::new(),
            air,
            false
        ))
    );
    // What the burst finds in the air: a flier, a grounded gryphon and the
    // towers tall enough to be shot out of it, and not a soldier.
    for name in ["zeppelin", "gryphon", "watch_tower", "guard_tower"] {
        let def = registry.entity(name).expect("the type is defined");
        assert!(
            targeting::reaches(&registry, air.into(), def),
            "'{name}' is out of the burst"
        );
    }
    let grunt = registry.entity("grunt").expect("the grunt is defined");
    assert!(!targeting::reaches(&registry, air.into(), grunt));
}

//
// ─── Targeting layers ──────────────────────────────────────────────────────────
//

#[test]
fn only_melee_shells_and_flat_guns_exclude_air() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let air = registry.layer(maps::AIR).expect("air layer is registered");

    // Every weapon declares its layers; what stays deliberate per type is what
    // it leaves out. Only the melee blades and bites — the dark templar's
    // among them — the shells, the flat guns of the wagon and the tank, the
    // naga's spear, the stilt walker's gun, and the undead's flat gun and
    // raised blades cannot answer what flies. The swarm's spawn bites like the
    // swarmling it is too young to be, and so do the burster and the tusker;
    // Brannoch, the boss's warden, fights hand to hand.
    let grounded: Vec<&str> = registry
        .entities()
        .filter(|def| def.can_attack())
        .filter(|def| registry.targets_of(def) & air == 0)
        .map(|def| def.name.as_str())
        .collect();

    assert_eq!(
        grounded,
        [
            "ancient_of_war_uprooted",
            "ancient_protector_uprooted",
            "brannoch",
            "burster",
            "dark_templar",
            "ghoul",
            "grunt",
            "hatchling",
            "huntress",
            "mortar",
            "naga",
            "necromancer",
            "nerubian_tower",
            "ravager",
            "siege_tank",
            "skeleton",
            "stilt_walker",
            "swarmling",
            "tank",
            "tree_of_life_uprooted",
            "tusker",
            "war_wagon",
            "zealot"
        ]
    );
}

#[test]
fn shells_deny_bodies_that_rolling_guns_leave() {
    let registry = ferrets_demo_content::load().expect("demo content loads");

    // Bringing siege is how an army denies a necromancer its material — and
    // it is the shells that do it, planted or carried. Everything that kills
    // by rolling up and firing leaves what it kills where it falls.
    for shelling in ["mortar", "siege_tank"] {
        let def = registry.entity(shelling).expect("siege is registered");
        assert_eq!(
            def.attack.as_ref().expect("siege fights").weapon().slain(),
            Slain::Nothing,
            "'{shelling}' leaves bodies to raise"
        );
    }
    for firing in ["tank", "grunt", "archer"] {
        let def = registry.entity(firing).expect("fighter is registered");
        assert_eq!(
            def.attack
                .as_ref()
                .expect("fighter fights")
                .weapon()
                .slain(),
            Slain::Remains,
            "'{firing}' denies the dead"
        );
    }
}

#[test]
fn machines_are_mended_by_workers_and_sheltered_like_soldiers() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let mortar = registry.entity("mortar").expect("mortar is registered");

    // Every worker mends what is built and what is machined, so a race's
    // siege is never a unit nothing can put back together.
    for name in ["peasant", "peon", "scv"] {
        let worker = registry.entity(name).expect("worker is registered");
        assert!(
            worker
                .repairer
                .as_ref()
                .expect("a worker mends")
                .repairs()
                .admits(mortar),
            "'{name}' cannot mend a machine"
        );
    }
    // And the tube rides where the soldiers ride, which is what its two
    // shelter slots are for.
    let bunker = registry.entity("bunker").expect("bunker is registered");
    assert!(
        bunker
            .transporter()
            .expect("the bunker shelters")
            .carries()
            .admits(mortar)
    );
    let wagon = registry
        .entity("war_wagon")
        .expect("war wagon is registered");
    assert!(
        wagon.tags.contains("mechanical"),
        "the orc's siege is a machine like every other, or nothing can mend it"
    );
}

#[test]
fn mortar_is_mended_not_healed_and_leaves_no_body() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let mortar = registry.entity("mortar").expect("mortar is registered");

    // A tube on a carriage: the medic passes it by, the SCV patches it up,
    // and what it leaves when it falls is wreckage nobody raises anything
    // from — unlike every other footsoldier of the demo.
    assert!(mortar.tags.contains("mechanical") && !mortar.tags.contains("biological"));
    assert!(
        mortar
            .dying
            .as_ref()
            .expect("the mortar takes a moment to fall")
            .leaves()
            .is_empty()
    );
    let archer = registry.entity("archer").expect("archer is registered");
    assert!(
        archer.tags.contains("biological")
            && !archer
                .dying
                .as_ref()
                .expect("the archer takes a moment to fall")
                .leaves()
                .is_empty(),
        "the infantry it walks with still falls as a body"
    );
}

#[test]
fn narrowed_weapons_still_reach_lake_boss() {
    let registry = ferrets_demo_content::load().expect("demo content loads");

    // The boss and its fleet are in the ground layer, as everything on the
    // surface is, so a weapon narrowed to the ground still fights them.
    for attacker in ["grunt", "mortar"] {
        let attacker = registry.entity(attacker).expect("attacker is registered");
        for victim in ["ship", "sea_fortress"] {
            let victim = registry.entity(victim).expect("victim is registered");
            assert!(
                targeting::reaches(&registry, registry.targets_of(attacker), victim),
                "'{}' can no longer reach '{}', so the lake boss is unfightable",
                attacker.name,
                victim.name
            );
        }
    }
}

#[test]
fn lake_boss_towers_into_air_and_answers_to_anti_air_by_declaration() {
    // The fortress occupies the air to close it to fliers; that alone does not
    // make it an air target — its declaration does.
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let ground = registry.layer(maps::GROUND).unwrap();
    let air = registry.layer(maps::AIR).unwrap();
    let fortress = registry
        .entity("sea_fortress")
        .expect("the fortress is registered");

    assert_eq!(
        fortress.location.expect("the fortress stands").occupies(),
        ground | air
    );
    // A weapon reaching the air alone answers it.
    assert!(targeting::reaches(&registry, air.into(), fortress));
}

#[test]
fn melee_cannot_reach_flier_but_ranged_can() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let flier = registry.entity("gryphon_aloft").expect("flier");

    assert!(
        !targeting::reaches(
            &registry,
            registry.targets_of(registry.entity("grunt").expect("grunt")),
            flier
        ),
        "melee reaches the air, so taking off would never shake a pursuer"
    );
    assert!(
        !targeting::reaches(
            &registry,
            registry.targets_of(registry.entity("mortar").expect("mortar")),
            flier
        ),
        "siege reaches the air, so it would shell a flier its blast cannot touch"
    );
    // The shaman is deliberately absent: it carries skills, not a weapon, so
    // it reaches nothing — the old reach-everything default used to hide that.
    // The watch tower is absent for the same reason: it only watches, and the
    // bolts belong to its upgrade.
    for answer in ["archer", "ship", "guard_tower"] {
        let answer = registry.entity(answer).expect("anti-air is registered");
        assert!(
            targeting::reaches(&registry, registry.targets_of(answer), flier),
            "'{}' cannot reach a flier, so nothing on that side answers one",
            answer.name
        );
    }
}

#[test]
fn watch_tower_stands_on_ground_and_answers_to_anti_air() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let ground = registry.layer(maps::GROUND).unwrap();
    let air = registry.layer(maps::AIR).unwrap();

    let tower = registry.entity("watch_tower").expect("tower is registered");
    let occupied = tower.location.expect("the tower has a location").occupies();

    // It holds the ground alone, so fliers pass over it...
    assert_eq!(occupied, *ground);
    // ...yet it is answerable in the air, which what it occupies could not
    // have said.
    assert_eq!(targeting::targetable(&registry, tower), ground | air);
}

#[test]
fn watch_tower_watches_and_guard_tower_fights() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let watch = registry.entity("watch_tower").expect("tower is registered");
    let guard = registry
        .entity("guard_tower")
        .expect("upgraded tower is registered");

    // The watcher is unarmed; the bolts are what the upgrade buys.
    assert!(
        watch.base_stat(EntityStatId::DAMAGE).is_none(),
        "the watch tower carries a weapon, so the upgrade buys nothing"
    );
    assert!(
        guard.base_stat(EntityStatId::DAMAGE).is_some(),
        "the guard tower is unarmed, so nothing on the orc side answers fliers"
    );
    // And the upgrade trades eyes for those bolts: the watcher sees farther
    // than the fighter it becomes.
    assert_eq!(
        watch.base_stat(EntityStatId::SIGHT_RANGE),
        Some(FixedU64::from_num(12))
    );
    assert_eq!(
        guard.base_stat(EntityStatId::SIGHT_RANGE),
        Some(FixedU64::from_num(10)),
        "the watch tower must outsee its armed upgrade"
    );
}

#[test]
fn boss_placements_stand_on_water_their_domains_take() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let data = skirmish::data(Projection::Isometric, MovementModel::Cell);
    let live = Map::from_data(&data, &registry);

    for placement in data
        .placements()
        .iter()
        .filter(|p| p.owner == Some(skirmish::BOSS))
    {
        let anchor = CellPos::new(placement.cell.0, placement.cell.1);
        assert!(
            live.nav_grid()
                .fits(anchor, shape_of(&registry, &live, &placement.type_name)),
            "boss '{}' at ({}, {}) is off the water its domain takes",
            placement.type_name,
            anchor.x,
            anchor.y
        );
    }
}

#[test]
fn boss_ships_come_at_half_health_and_fortress_full() {
    let data = skirmish::data(Projection::Isometric, MovementModel::Cell);
    for placement in data
        .placements()
        .iter()
        .filter(|placement| placement.owner == Some(skirmish::BOSS))
    {
        let expected = match placement.type_name.as_str() {
            "ship" => vec![("health".to_string(), PoolInitial::Share(fixed("0.5")))],
            "sea_fortress" | "brannoch" => Vec::new(),
            other => {
                unreachable!("the boss places only ships, its fortress and Brannoch, not {other}")
            }
        };
        assert_eq!(placement.pools, expected, "{}", placement.type_name);
    }
}

#[test]
fn gryphon_edges_wear_different_terms() {
    let registry = ferrets_demo_content::load().expect("demo content loads");

    // Taking off checks nothing early and costs a beat of energy, read from the
    // form's own quickenable stat; landing is free, paced by a plain tick
    // count, and reserves its ground. Both are committed.
    let grounded = registry.entity("gryphon").expect("gryphon is registered");
    let [take_off] = grounded.morphs.as_slice() else {
        panic!("the grounded gryphon declares exactly one transition");
    };
    let morph_time = registry
        .entity_stat("morph_time")
        .expect("demo declares its morph_time stat");
    assert_eq!(take_off.into_type(), "gryphon_aloft");
    assert_eq!(
        take_off.time(),
        Quantity::Stat(morph_time),
        "the take-off window is not the quickenable stat"
    );
    assert_eq!(take_off.placement(), MorphPlacement::Revalidate);
    assert_eq!(take_off.cancel(), MorphCancel::Committed);
    assert_eq!(take_off.costs(), [Cost::Energy(FixedU64::from_num(20))]);

    let aloft = registry
        .entity("gryphon_aloft")
        .expect("airborne form is registered");
    let [landing] = aloft.morphs.as_slice() else {
        panic!("the airborne gryphon declares exactly one transition");
    };
    assert_eq!(landing.into_type(), "gryphon");
    assert_eq!(landing.time(), Quantity::from(20));
    assert_eq!(landing.placement(), MorphPlacement::Reserve);
    assert_eq!(landing.cancel(), MorphCancel::Committed);
    assert!(landing.costs().is_empty(), "landing is free");
    assert!(
        aloft.train_time.is_none() && aloft.price.is_empty(),
        "the airborne form is not producible, only changeable into"
    );
}

#[test]
fn tower_upgrade_is_paid_and_refundable() {
    let registry = ferrets_demo_content::load().expect("demo content loads");

    let tower = registry.entity("watch_tower").expect("tower is registered");
    let [upgrade] = tower.morphs.as_slice() else {
        panic!("the watch tower declares exactly one transition");
    };
    assert_eq!(upgrade.into_type(), "guard_tower");
    assert_eq!(upgrade.time(), Quantity::from(60));
    assert_eq!(upgrade.placement(), MorphPlacement::Reserve);
    assert_eq!(upgrade.cancel(), MorphCancel::Refundable);
    assert_eq!(
        upgrade.costs(),
        [Cost::Resources(price::from([("gold", 80), ("wood", 20)]))]
    );

    let upgraded = registry
        .entity("guard_tower")
        .expect("upgraded tower is registered");
    assert!(
        !produced(&registry, "guard_tower"),
        "the upgraded tower is not producible, only changeable into"
    );
    // Priced and paced by what it took to have one standing: 120 gold, 40 wood
    // and 70 ticks raising the watch tower, 80 gold, 20 wood and 60 ticks
    // upgrading it.
    assert_eq!(
        upgraded.price,
        price::from([("gold", 200), ("wood", 60)]),
        "a peon mends the upgraded tower against what it cost to have"
    );
    assert_eq!(upgraded.rise_time(), Some(130));
    assert!(
        upgraded.tags.contains("building"),
        "an upgraded tower must still count as a standing base"
    );
}

//
// ─── Terrans ──────────────────────────────────────────────────────────────────
//

#[test]
fn terran_gold_comes_through_refinery_alone() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let scv = registry.entity("scv").expect("scv defined");
    let gold = scv
        .resource_carrier
        .as_ref()
        .expect("an scv carries")
        .harvest_data("gold")
        .expect("it carries gold");

    // One scv at a time, inside the building while it works.
    assert_eq!(
        gold.presence(),
        &WorkPresence::Hidden {
            crew: CrewLimit::ONE
        }
    );
    // And a refinery is the only source it may work: a bare seam is one the
    // scv turns down, however much gold is in it.
    assert_eq!(gold.sources(), &Kinds::types(["refinery"]));
    let source = |name: &str| registry.entity(name).expect("source is registered");
    assert!(gold.sources().admits(source("refinery")));
    assert!(!gold.sources().admits(source("gold_mine")));

    // The refinery seats builders and nobody else.
    let refinery = registry.entity("refinery").expect("refinery defined");
    let berths = refinery.berths.as_ref().expect("the refinery seats");
    assert_eq!(berths.group("rim").map(|group| group.slots()), Some(1));
    assert!(berths.group("shaft").is_none());
}

#[test]
fn every_terran_production_building_flies_but_depot() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    for (grounded, aloft) in [
        ("command_center", "command_center_aloft"),
        ("barracks", "barracks_aloft"),
        ("factory", "factory_aloft"),
    ] {
        let down = registry.entity(grounded).expect("grounded form defined");
        let up = registry.entity(aloft).expect("aloft form defined");
        assert_eq!(
            down.morphs.first().map(|change| change.into_type()),
            Some(aloft)
        );
        assert_eq!(
            up.morphs.first().map(|change| change.into_type()),
            Some(grounded)
        );
        // Aloft it trains nothing and docks nothing: a building in transit.
        assert!(up.trainer.is_none());
        assert!(up.docks.is_empty());
        // That it is airborne is `fliers_live_on_air_alone`'s to say; here it
        // only has to be able to leave the ground at all.
        assert!(up.can_move(), "and it moves");
    }

    // The depot is the exception the name promises: it stays on the ground,
    // changing only into its lowered form.
    let depot = registry
        .entity("supply_depot")
        .expect("supply_depot defined");
    assert_eq!(
        depot
            .morphs
            .iter()
            .map(|change| change.into_type())
            .collect::<Vec<_>>(),
        ["supply_depot_lowered"]
    );
    assert!(!depot.can_move());
}

#[test]
fn planted_tank_carries_rolling_price_and_training_plus_planting_time() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let planted = registry.entity("siege_tank").expect("siege_tank defined");

    assert!(
        !produced(&registry, "siege_tank"),
        "a factory rolls out tanks, not planted ones"
    );
    // 150 gold and 100 wood to train the tank, nothing more to dig in, over a
    // hundred ticks of training and sixty of planting.
    assert_eq!(
        planted.price,
        price::from([("gold", 150), ("wood", 100)]),
        "an SCV bills a share of what the tank cost to have planted"
    );
    assert_eq!(planted.train_time, Some(160));
    assert!(
        planted.tags.contains("mechanical"),
        "and mends as a machine, planted or not"
    );
}

#[test]
fn command_center_stands_in_scaffolding_while_rising() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let scaffolding = registry
        .entity_buff("scaffolding")
        .expect("the scaffolding is registered");
    assert_eq!(
        registry.entity_buff_def(scaffolding).lasting,
        Lasting::While(Requirement::Unless(Box::new(Requirement::Risen)))
    );
    assert!(
        registry
            .entity("command_center")
            .expect("command_center is registered")
            .passives
            .contains(&scaffolding)
    );
}

#[test]
fn every_finished_terran_building_burns_under_its_fire_line() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let on_fire = registry
        .entity_buff("on_fire")
        .expect("the fire is registered");
    let fire = registry.entity_buff_def(on_fire);
    assert_eq!(
        fire.lasting,
        Lasting::While(Requirement::All(vec![
            Requirement::Risen,
            Requirement::Health(Bound::Share(Threshold::Under(fixed("0.34")))),
        ]))
    );
    // Three points a second at 20 Hz: 0.15 a tick onto the drain.
    assert_eq!(
        fire.effects,
        vec![EntityEffect::Modifiers(EntityModifiers::Stats(vec![
            EntityModifier {
                stat: EntityStatId::HEALTH_DRAIN,
                op: ModifierOp::FlatAdd,
                magnitude: "0.15".parse::<FixedI64>().unwrap(),
            }
        ]))]
    );

    // Every Terran building, aloft forms included, bears the fire and carries
    // the drain it moves beside its health; no other race's building bears it.
    for def in registry.entities() {
        let building = def.tags.contains("building");
        let terran = def.race.as_deref() == Some("terran");
        assert_eq!(
            def.passives.contains(&on_fire),
            building && terran,
            "{} bears the fire iff it is a Terran building",
            def.name
        );
        if building && terran {
            assert!(
                def.base_stat(EntityStatId::HEALTH_DRAIN).is_some(),
                "{} carries the drain the fire moves",
                def.name
            );
        }
    }
}

#[test]
fn every_terran_building_rises_from_tenth_of_its_health() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let tenth = RisePool::FollowsWork(RisePoolInitial::Share(fixed("0.1")));
    for def in registry.entities() {
        let Some(rise) = &def.rise else {
            continue;
        };
        let terran = def.race.as_deref() == Some("terran");
        assert_eq!(
            rise.pool(PoolId::HEALTH) == Some(tenth),
            terran,
            "{} rises from a tenth of its health iff it is a Terran building",
            def.name
        );
    }
    // The comsat station gains its energy only once risen.
    let comsat = registry
        .entity("comsat_station")
        .and_then(|def| def.rise.as_ref())
        .expect("the comsat station rises");
    assert_eq!(comsat.pool(PoolId::ENERGY), Some(RisePool::GainedOnRisen));
}

#[test]
fn casters_start_at_quarter_of_their_energy() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let quarter = PoolInitial::Share(fixed("0.25"));
    let energy_initial = |name: &str| {
        registry
            .entity(name)
            .and_then(|def| def.base_stats.pool(PoolId::ENERGY))
            .map(|pool| pool.initial())
    };
    for caster in [
        "archer",
        "medic",
        "shaman",
        "comsat_station",
        "wraith",
        "necromancer",
    ] {
        assert_eq!(energy_initial(caster), Some(quarter), "{caster}");
    }
    // The gryphon's energy pays for taking off, not for casting: full.
    assert_eq!(energy_initial("gryphon"), Some(PoolInitial::Full));
}

#[test]
fn tank_is_built_with_tech_lab_docked_or_once_siege_tech_is_known() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let siege_tech = registry.research("siege_tech").expect("siege tech");
    let tank = registry.entity("tank").expect("tank is registered");
    assert_eq!(
        tank.requires,
        vec![Requirement::Any(vec![
            Requirement::Annexed("tech_lab".to_string()),
            Requirement::Research(siege_tech),
        ])]
    );
}

#[test]
fn each_demo_unit_passive_holds_on_its_requirement() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let frenzy_ritual = registry.research("frenzy_ritual").expect("frenzy ritual");
    let at_sea = Requirement::Over {
        terrains: Terrains::Only(registry.terrain("deep_water").expect("deep water").into()),
        coverage: Coverage::Every,
        layers: registry.layer("ground").expect("ground").into(),
    };
    let expected: [(&str, &str, Requirement); 7] = [
        ("marine", "combat_drugs", Requirement::UnhurtFor(200)),
        ("naga", "swimming", at_sea),
        ("huntress", "shadowmeld", Requirement::IdleFor(40)),
        (
            "grunt",
            "enraged",
            Requirement::All(vec![
                Requirement::Health(Bound::Share(Threshold::Under(fixed("0.3")))),
                Requirement::Research(frenzy_ritual),
            ]),
        ),
        (
            "shaman",
            "spent",
            Requirement::Energy(Bound::Amount(Threshold::Under(FixedU64::from_num(20)))),
        ),
        (
            "tank",
            "limping",
            Requirement::Health(Bound::Share(Threshold::Under(fixed("0.5")))),
        ),
        (
            "necromancer",
            "composed",
            Requirement::Health(Bound::Share(Threshold::AtLeast(FixedU64::ONE))),
        ),
    ];
    for (type_name, passive, requirement) in expected {
        let id = registry
            .entity_buff(passive)
            .expect("the passive is registered");
        let def = registry.entity(type_name).expect("the type is registered");
        assert_eq!(def.passives, vec![id], "{type_name} bears {passive} alone");
        assert_eq!(
            registry.entity_buff_def(id).lasting,
            Lasting::While(requirement),
            "{passive} holds on its own requirement"
        );
    }
}

#[test]
fn shipyard_stands_in_shallows_and_trains_galleys() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let shallow = registry
        .terrain("shallow_water")
        .expect("shallow water is registered");
    let shore = registry.domain("shore").expect("shore is registered");
    assert_eq!(
        registry.domain_def(shore).terrains(),
        Terrains::Only(shallow.into())
    );

    let shipyard = registry.entity("shipyard").expect("shipyard is registered");
    let location = shipyard.location.expect("a shipyard stands somewhere");
    assert_eq!(location.domain(), shore);
    assert_eq!(location.size(), CellSize::new(2, 2));
    assert_eq!(location.solidity(), Solidity::Solid);
    assert_eq!(shipyard.price, price::from([("gold", 150), ("wood", 100)]));
    assert_eq!(
        shipyard
            .trainer
            .as_ref()
            .expect("the shipyard trains")
            .trains()
            .collect::<Vec<_>>(),
        ["galley"]
    );
    let peasant = registry.entity("peasant").expect("peasant is registered");
    assert!(
        peasant
            .builder
            .as_ref()
            .expect("the peasant builds")
            .builds()
            .any(|name| name == "shipyard")
    );

    let galley = registry.entity("galley").expect("galley is registered");
    assert_eq!(
        galley.location.expect("a galley sails").domain(),
        registry.domain("naval").expect("naval is registered")
    );
    assert_eq!(galley.price, price::from([("gold", 120), ("wood", 60)]));
    assert_eq!(galley.train_time, Some(90));
    assert_eq!(
        galley.base_stat(EntityStatId::SUPPLY_COST),
        Some(FixedU64::from_num(2))
    );
}

#[test]
fn supply_depot_lowers_underfoot_and_raises_reserving_its_ground() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let raised = registry
        .entity("supply_depot")
        .expect("supply_depot is registered");
    let lowered = registry
        .entity("supply_depot_lowered")
        .expect("supply_depot_lowered is registered");

    assert_eq!(
        raised.location.expect("a depot stands").solidity(),
        Solidity::Solid
    );
    assert_eq!(
        lowered.location.expect("a depot stands").solidity(),
        Solidity::Underfoot
    );
    // Half a second each way at 20 Hz, free; raising reserves the ground.
    let [lower] = raised.morphs.as_slice() else {
        panic!("the raised depot changes only into its lowered form");
    };
    assert_eq!(lower.into_type(), "supply_depot_lowered");
    assert_eq!(lower.time(), Quantity::from(10));
    assert_eq!(lower.placement(), MorphPlacement::Revalidate);
    let [raise] = lowered.morphs.as_slice() else {
        panic!("the lowered depot changes only into its raised form");
    };
    assert_eq!(raise.into_type(), "supply_depot");
    assert_eq!(raise.time(), Quantity::from(10));
    assert_eq!(raise.placement(), MorphPlacement::Reserve);
    // It keeps its supply of 6 either way.
    assert_eq!(
        raised.base_stat(EntityStatId::SUPPLY_PROVIDED),
        Some(FixedU64::from_num(6))
    );
    assert_eq!(
        lowered.base_stat(EntityStatId::SUPPLY_PROVIDED),
        Some(FixedU64::from_num(6))
    );
}

#[test]
fn terran_changed_forms_are_mended_like_buildings_they_change_from() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    for (form, origin) in [
        ("supply_depot_lowered", "supply_depot"),
        ("command_center_aloft", "command_center"),
        ("barracks_aloft", "barracks"),
        ("factory_aloft", "factory"),
    ] {
        let form_def = registry.entity(form).expect("the form is registered");
        let origin_def = registry.entity(origin).expect("the origin is registered");
        assert_eq!(
            form_def.price, origin_def.price,
            "{form} bills like {origin}"
        );
        assert_eq!(
            form_def.production_time(),
            origin_def.production_time(),
            "{form} is mended at {origin}'s pace"
        );
    }
}

#[test]
fn naga_submerges_only_over_deep_water() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let at_sea = Requirement::Over {
        terrains: Terrains::Only(registry.terrain("deep_water").expect("deep water").into()),
        coverage: Coverage::Every,
        layers: registry.layer("ground").expect("ground").into(),
    };
    let submerge = registry.skill("submerge").expect("submerge");
    let submerged = registry.entity_buff("submerged").expect("submerged");

    assert!(
        registry
            .entity("naga")
            .expect("naga")
            .skills
            .contains(&submerge)
    );
    assert_eq!(
        registry.skill_def(submerge).expect("submerge").requires,
        vec![at_sea.clone()]
    );
    assert_eq!(
        registry.skill_def(submerge).expect("submerge").cooldown,
        200
    );
    // It dives without stopping what the naga was doing.
    let caster = &registry.skill_def(submerge).expect("submerge").caster;
    assert_matches!(
        caster,
        SkillCaster::Entity {
            casting: Casting::Transient,
            ..
        }
    );
    let buff = registry.entity_buff_def(submerged);
    assert_eq!(buff.lasting, Lasting::While(at_sea));
    assert_eq!(buff.effects, vec![EntityEffect::Conceal]);
    // Its spear brings it up.
    assert_eq!(buff.interrupted_by, vec![Interruption::Attack]);

    // At sea it swims half again as fast as it walks.
    let swimming = registry.entity_buff_def(registry.entity_buff("swimming").expect("swimming"));
    assert_eq!(
        swimming.effects,
        vec![EntityEffect::Modifiers(EntityModifiers::Stats(vec![
            EntityModifier {
                stat: EntityStatId::SPEED,
                op: ModifierOp::PercentAdd,
                magnitude: "0.5".parse::<FixedI64>().unwrap(),
            }
        ]))]
    );
}

//
// ─── Undead ───────────────────────────────────────────────────────────────────
//

#[test]
fn raising_dead_names_bodies_it_raises_from() {
    let registry = ferrets_demo_content::load().expect("demo content loads");

    let raise_dead = registry
        .skill("raise_dead")
        .expect("raise_dead is registered");
    let def = registry
        .skill_def(raise_dead)
        .expect("handle came from this registry");
    let SkillCaster::Entity { effect, .. } = &def.caster else {
        panic!("a necromancer casts it, not the player");
    };

    // Bodies and bodies only: an unnamed filter would raise skeletons out of
    // whatever else the field came to leave lying.
    assert_eq!(
        effect.target(),
        EntityCastTarget::Fallen {
            kinds: &Kinds::only([Kind::Type("corpse".to_string())]),
            reach: Reach::Within(Area::Around(Quantity::from(6))),
        }
    );
    let EntityCastEffect::Summon {
        entity_type, count, ..
    } = effect
    else {
        panic!("what it does with a body is raise something from it");
    };
    assert_eq!(
        (registry.def(*entity_type).name.as_str(), *count),
        ("skeleton", Quantity::from(2))
    );
}

#[test]
fn hall_rising_into_next_form_still_takes_wood() {
    let registry = ferrets_demo_content::load().expect("demo content loads");

    // A ghoul with a load does not wait out the change: the form a hall wears
    // while it grows accepts what the finished hall accepts.
    for rising in ["halls_of_the_dead_rising", "black_citadel_rising"] {
        let def = registry.entity(rising).expect("rising hall is registered");
        assert!(
            def.resource_storage
                .as_ref()
                .expect("rising hall stores")
                .accepts("wood")
        );
    }
}

#[test]
fn rising_hall_carries_tier_it_has_reached() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let tagged = |name: &str| {
        registry
            .entity(name)
            .expect("hall is registered")
            .tags
            .contains("grown_hall")
    };

    // A tier is reached when its growth finishes: the necropolis rising into
    // the halls of the dead has not reached it yet, while the halls rising
    // into the citadel keep the tier they already stand at — so a temple
    // ordered during that second growth is not refused.
    assert!(!tagged("necropolis"));
    assert!(!tagged("halls_of_the_dead_rising"));
    assert!(tagged("halls_of_the_dead"));
    assert!(tagged("black_citadel_rising"));
    assert!(tagged("black_citadel"));
}

#[test]
fn last_hall_is_only_one_that_fights() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let air = registry.layer(maps::AIR).expect("air layer is registered");

    for quiet in ["necropolis", "halls_of_the_dead"] {
        let def = registry.entity(quiet).expect("hall is registered");
        assert!(def.attack.is_none(), "'{quiet}' answers for itself");
    }
    let citadel = registry
        .entity("black_citadel")
        .expect("black citadel is registered");
    assert!(citadel.attack.is_some());
    assert!(
        registry.targets_of(citadel) & air != 0,
        "the citadel's bolts cannot answer what flies over it"
    );
    assert!(
        citadel.trainer.is_some(),
        "the citadel trains acolytes like the halls before it"
    );
}

#[test]
fn ziggurat_and_ghoul_numbers_hold_as_declared() {
    let registry = ferrets_demo_content::load().expect("demo content loads");

    // Ten supply for eighty gold and thirty wood — eight gold a point, where
    // a farm's six for forty and twenty is under seven.
    let ziggurat = registry.entity("ziggurat").expect("ziggurat is registered");
    assert_eq!(
        ziggurat.base_stat_as_u32(EntityStatId::SUPPLY_PROVIDED),
        Some(10)
    );
    assert_eq!(ziggurat.price, price::from([("gold", 80), ("wood", 30)]));

    // And the ghoul stands in the line for one supply, like every other
    // race's, swinging eight damage every eight ticks.
    let ghoul = registry.entity("ghoul").expect("ghoul is registered");
    assert_eq!(ghoul.base_stat_as_u32(EntityStatId::SUPPLY_COST), Some(1));
    assert_eq!(ghoul.base_stat_as_u32(EntityStatId::DAMAGE), Some(8));
    assert_eq!(ghoul.base_stat_as_u32(EntityStatId::ATTACK_PERIOD), Some(8));
}

#[test]
fn hardened_towers_and_grown_halls_carry_what_they_cost() {
    let registry = ferrets_demo_content::load().expect("demo content loads");

    // A ziggurat is 80 gold, 30 wood and a hundred ticks; hardening adds a
    // hundred gold for the spirit tower and 120 gold with 40 wood for the
    // nerubian one, over seventy ticks either way.
    for (tower, gold, wood) in [("spirit_tower", 180, 30), ("nerubian_tower", 200, 70)] {
        let def = registry.entity(tower).expect("tower is registered");
        assert!(
            !produced(&registry, tower),
            "'{tower}' is only hardened into"
        );
        assert_eq!(def.price, price::from([("gold", gold), ("wood", wood)]));
        assert_eq!(def.rise_time(), Some(170));
    }

    // A necropolis is 350 gold over 180 ticks, and each growth adds 150 gold
    // over 120 more.
    for (hall, gold, time) in [("halls_of_the_dead", 500, 300), ("black_citadel", 650, 420)] {
        let def = registry.entity(hall).expect("hall is registered");
        assert!(!produced(&registry, hall), "'{hall}' is only grown into");
        assert_eq!(def.price, price::from([("gold", gold)]));
        assert_eq!(def.rise_time(), Some(time));
    }
}

#[test]
fn haunted_mine_seats_five_acolytes_in_star() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let mine = registry
        .entity("haunted_mine")
        .expect("haunted mine is registered");

    let group = mine
        .berths
        .as_ref()
        .expect("the mine seats its acolytes")
        .group("crypt")
        .expect("the mine's berths are the crypt group");
    // Five points of a star about the mine's middle, two standing on its own
    // ground and three a half-cell outside it — one spot each, so five at
    // work stand the points rather than crowding a rim.
    assert_eq!(
        group.points(),
        [
            berth("1.0", "2.2"),
            berth("-0.1", "1.4"),
            berth("0.3", "0.0"),
            berth("1.7", "0.0"),
            berth("2.1", "1.4"),
        ]
    );
    assert_eq!(group.slots(), 5);
}

//
// ─── Concealment and detection ────────────────────────────────────────────────
//

#[test]
fn true_sight_watches_nothing_and_reveals_ground_and_air() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let ground = registry
        .layer(maps::GROUND)
        .expect("ground layer is registered");
    let air = registry.layer(maps::AIR).expect("air layer is registered");

    // A detector sees by its own eyes; the field only says what hides under
    // it is seen. Over any cell, so the sea shelters no cloaked flier.
    let true_sight = field_def(&registry, "true_sight");
    assert_eq!(true_sight.watches(), None);
    assert_eq!(true_sight.detection(), Detection::Reveals(ground | air));
    assert_eq!(true_sight.terrains(), Terrains::Any);

    // Nothing else detects: creep watches, the veil hides, smoke and fog
    // clouds block sight, the rest watch nothing.
    for field in ["creep", "power", "blight", "veil", "smoke", "fog_cloud"] {
        assert_eq!(
            field_def(&registry, field).detection(),
            Detection::Blind,
            "'{field}' detects nothing"
        );
    }
}

#[test]
fn every_race_has_detector_sourcing_true_sight() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let true_sight = registry
        .field("true_sight")
        .expect("true_sight is registered");

    for (detector, cells) in [
        ("photon_cannon", 7),
        ("observer", 9),
        ("overlord", 8),
        ("missile_turret", 7),
        ("bunker", 6),
        ("watch_tower", 8),
        ("ancient_protector", 7),
        ("spirit_tower", 7),
    ] {
        let def = registry.entity(detector).expect("detector is registered");
        let source = def
            .field_sources
            .iter()
            .find(|source| source.field() == true_sight)
            .unwrap_or_else(|| panic!("'{detector}' sources true sight"));
        assert_eq!(
            source.area(),
            Area::Around(Quantity::from(cells)),
            "'{detector}' detects to {cells}"
        );
    }
    for blind in [
        "dark_templar",
        "wraith",
        "arbiter",
        "marine",
        "zealot",
        "guard_tower",
        "ancient_protector_uprooted",
        "nerubian_tower",
    ] {
        let def = registry.entity(blind).expect("type is registered");
        assert!(
            def.field_sources
                .iter()
                .all(|source| source.field() != true_sight),
            "'{blind}' detects nothing"
        );
    }
}

#[test]
fn dark_templar_observer_and_burrowed_swarmling_are_concealed_by_type() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    for concealed in ["dark_templar", "observer", "swarmling_burrowed"] {
        let def = registry.entity(concealed).expect("type is registered");
        assert_eq!(def.concealment, Concealment::Concealed, "'{concealed}'");
    }
    // The wraith hides by its cloak, not by what it is; the swarmling above
    // ground hides by nothing.
    for exposed in ["wraith", "swarmling", "zealot", "arbiter", "marine"] {
        let def = registry.entity(exposed).expect("type is registered");
        assert_eq!(def.concealment, Concealment::Exposed, "'{exposed}'");
    }
}

#[test]
fn cloak_is_buff_kept_up_from_energy_that_nothing_but_decloak_ends() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let cloaked = registry
        .entity_buff("cloaked")
        .expect("cloaked is registered");
    let buff = registry.entity_buff_def(cloaked);

    assert_eq!(buff.effects, vec![EntityEffect::Conceal]);
    assert_eq!(
        buff.lasting,
        Lasting::Upkeep {
            costs: vec![Cost::Energy(fixed("0.25"))],
            period: 1,
        }
    );
    assert!(
        buff.interrupted_by.is_empty(),
        "shooting and casting keep the cloak"
    );

    // Two buttons: one puts the buff on for a price, the other takes it off.
    let cloak = skill_effect(&registry, "cloak");
    assert_eq!(
        cloak,
        EntityCastEffect::ApplyBuff {
            buff: cloaked,
            on: Recipient::Caster,
        }
    );
    let decloak = skill_effect(&registry, "decloak");
    assert_eq!(
        decloak,
        EntityCastEffect::RemoveBuff {
            buff: cloaked,
            on: Recipient::Caster,
        }
    );

    let wraith = registry.entity("wraith").expect("wraith is registered");
    assert!(
        wraith.has_pool(PoolId::ENERGY),
        "the cloak is paid from a pool it has"
    );
    assert_eq!(
        wraith.skills,
        vec![
            registry.skill("cloak").expect("cloak is registered"),
            registry.skill("decloak").expect("decloak is registered"),
        ]
    );
}

#[test]
fn huntress_ambush_conceals_until_she_strikes_or_is_struck() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let ambushing = registry
        .entity_buff("ambushing")
        .expect("ambushing is registered");
    let buff = registry.entity_buff_def(ambushing);

    assert_eq!(buff.effects, vec![EntityEffect::Conceal]);
    // Fifteen seconds at 20 Hz.
    assert_eq!(buff.lasting, Lasting::For(300));
    assert_eq!(
        buff.interrupted_by,
        vec![Interruption::Attack, Interruption::Hit]
    );

    assert_eq!(
        skill_effect(&registry, "ambush"),
        EntityCastEffect::ApplyBuff {
            buff: ambushing,
            on: Recipient::Caster,
        }
    );
    let huntress = registry.entity("huntress").expect("huntress is registered");
    assert_eq!(
        huntress.skills,
        vec![
            registry.skill("ambush").expect("ambush is registered"),
            registry.skill("dash").expect("dash is registered"),
        ]
    );
}

#[test]
fn huntress_dashes_four_cells_without_stopping_to_cast() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let dash = registry
        .skill_def(registry.skill("dash").expect("dash is registered"))
        .expect("dash is defined");

    // Five seconds at 20 Hz.
    assert_eq!(dash.cooldown, 100);
    let SkillCaster::Entity {
        costs,
        casting,
        effect,
    } = &dash.caster
    else {
        panic!("dash is cast by an entity");
    };
    assert!(costs.is_empty());
    assert_eq!(*casting, Casting::Transient);
    assert_eq!(
        *effect,
        EntityCastEffect::Relocate {
            journey: Box::new(Journey::FromCaster {
                party: CasterParty::Caster,
                to: FromCasterTo::Aim(Away::Ground {
                    reach: Reach::Within(Area::Around(Quantity::from(4))),
                }),
            }),
            landing: Landing::Sighted,
        }
    );
}

#[test]
fn binder_dominates_enemy_and_neutral_units_with_their_passengers() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let domination = registry
        .skill("domination")
        .expect("domination is registered");
    let binder = registry.entity("binder").expect("binder is registered");
    assert_eq!(binder.skills, vec![domination]);
    assert!(
        registry
            .entity("gateway")
            .expect("gateway is registered")
            .trainer
            .as_ref()
            .is_some_and(|trainer| trainer.can_train("binder")),
        "the gateway trains the binder"
    );

    let def = registry
        .skill_def(domination)
        .expect("domination is defined");
    let SkillCaster::Entity {
        costs,
        casting,
        effect,
    } = &def.caster
    else {
        panic!("domination is cast by an entity");
    };
    assert_eq!(costs, &vec![Cost::Energy(FixedU64::from_num(150))]);
    assert_eq!(*casting, Casting::Instant);
    assert_eq!(
        *effect,
        EntityCastEffect::ChangeOwner {
            whom: Whom {
                relations: Relations::from(Relation::Enemy) | Relation::Neutral,
                kinds: Kinds::only([
                    Kind::Tag("biological".to_string()),
                    Kind::Tag("mechanical".to_string()),
                ]),
            },
            reach: Reach::Within(Area::Around(Quantity::from(7))),
            scope: OwnerChangeScope::TargetWithPassengers,
            supply: SupplyCap::Uncapped,
        }
    );
}

#[test]
fn arbiter_veils_its_side_but_not_itself() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let veil = registry.field("veil").expect("veil is registered");

    let arbiter = registry.entity("arbiter").expect("arbiter is registered");
    let [source] = arbiter.field_sources.as_slice() else {
        panic!("the arbiter projects exactly one field");
    };
    assert_eq!(
        (source.field(), source.area()),
        (veil, Area::Around(Quantity::from(4)))
    );
    assert!(
        arbiter.field_effects.is_empty(),
        "the veil conceals nothing of the arbiter's own"
    );

    // Every conclave unit answers to an allied veil over every cell it stands
    // on — the deliberate exception in decision 18's table, since a body half
    // out of the veil is half in the open.
    for veiled in ["probe", "zealot", "dark_templar", "observer"] {
        let def = registry.entity(veiled).expect("type is registered");
        let effect = def
            .field_effects
            .iter()
            .find(|effect| effect.field() == veil)
            .unwrap_or_else(|| panic!("'{veiled}' answers to the veil"));
        assert_eq!(
            (
                effect.of(),
                effect.coverage(),
                effect.on(FieldSide::Inside),
                effect.on(FieldSide::Outside)
            ),
            (
                Relations::FRIENDLY,
                Coverage::Every,
                &[EntityEffect::Conceal][..],
                &[][..]
            ),
            "'{veiled}'"
        );
    }
}

#[test]
fn declared_coverage_matches_what_each_effect_means() {
    let registry = ferrets_demo_content::load().expect("demo content loads");

    // A coverage says how much of a footprint must be covered to stand
    // inside; outside is the rest. A conclave structure idles unless wholly
    // powered, and is veiled only wholly inside the veil; a swarmling is
    // quick with a toe on creep, and a larva and a finished pit wither only
    // wholly off it.
    for (type_name, field_name, expected) in [
        ("gateway", "power", Coverage::Every),
        ("photon_cannon", "power", Coverage::Every),
        ("swarmling", "creep", Coverage::Any),
        ("larva", "creep", Coverage::Any),
        ("spawning_pit", "creep", Coverage::Any),
        ("zealot", "veil", Coverage::Every),
        ("dark_templar", "veil", Coverage::Every),
    ] {
        let def = registry
            .entity(type_name)
            .unwrap_or_else(|| panic!("'{type_name}' is registered"));
        let field = registry
            .field(field_name)
            .unwrap_or_else(|| panic!("'{field_name}' is registered"));
        let effect = def
            .field_effects
            .iter()
            .find(|e| e.field() == field)
            .unwrap_or_else(|| panic!("'{type_name}' answers to '{field_name}'"));
        assert_eq!(
            effect.coverage(),
            expected,
            "'{type_name}' against '{field_name}'"
        );
    }
}

#[test]
fn scanner_sweep_detects_what_it_watches() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let ground = registry
        .layer(maps::GROUND)
        .expect("ground layer is registered");
    let air = registry.layer(maps::AIR).expect("air layer is registered");

    let EntityCastEffect::Watch { detection, .. } = skill_effect(&registry, "scanner_sweep") else {
        panic!("the sweep is a watch");
    };
    assert_eq!(detection, Detection::Reveals(ground | air));
}

#[test]
fn hall_creep_reaches_its_spread_and_fertile_creep_carries_it_further() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let creep = registry.field("creep").expect("creep is registered");
    let spread = registry
        .entity_stat("creep_spread")
        .expect("creep spread is registered");
    let fertile = registry
        .research("fertile_creep")
        .expect("fertile creep is registered");
    for hall in ["hatchery", "hive_cocoon", "hive"] {
        let def = registry.entity(hall).expect("hall is registered");
        let source = def
            .field_sources
            .iter()
            .find(|source| source.field() == creep)
            .unwrap_or_else(|| panic!("'{hall}' spreads creep"));
        assert_eq!(
            source.area(),
            Area::Around(Quantity::Stat(spread)),
            "'{hall}'"
        );
        assert_eq!(
            def.base_stat(spread),
            Some(FixedU64::from_num(10)),
            "'{hall}'"
        );
    }
    for hall in ["hatchery", "hive"] {
        assert!(
            registry
                .entity(hall)
                .and_then(|def| def.researcher.as_ref())
                .is_some_and(|researcher| researcher.can_research(fertile)),
            "'{hall}' researches fertile creep"
        );
    }
    let buff = registry
        .research_def(fertile)
        .and_then(|research| research.buff)
        .expect("fertile creep grants a buff");
    assert_eq!(
        registry.player_buff_def(buff).entity_modifiers,
        vec![EntityModifiers::Stats(vec![EntityModifier {
            stat: spread,
            op: ModifierOp::FlatAdd,
            magnitude: FixedI64::from_num(4),
        }])]
    );
}

#[test]
fn burrow_is_researched_at_hall_and_dug_out_onto_nearest_ground() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let burrow = registry.research("burrow").expect("burrow is registered");
    for hall in ["hatchery", "hive"] {
        let def = registry.entity(hall).expect("hall is registered");
        assert!(
            def.researcher
                .as_ref()
                .is_some_and(|researcher| researcher.can_research(burrow)),
            "'{hall}' researches burrow"
        );
    }

    let swarmling = registry
        .entity("swarmling")
        .expect("swarmling is registered");
    let digging = swarmling
        .morphs
        .iter()
        .find(|change| change.into_type() == "swarmling_burrowed")
        .expect("the swarmling digs in");
    assert_eq!(digging.requires(), [Requirement::Research(burrow)]);
    assert_eq!(digging.placement(), MorphPlacement::Revalidate);
    assert_eq!(digging.cancel(), MorphCancel::Committed);
    assert!(digging.costs().is_empty(), "digging in is free");

    // Under the ground it claims no cell, so a swarmling walks over it, but
    // it is still there and nothing is raised on top of it; it moves nowhere
    // and bites nothing, and comes up wherever the nearest free ground is.
    let burrowed = registry
        .entity("swarmling_burrowed")
        .expect("swarmling_burrowed is registered");
    assert_eq!(
        burrowed.location.map(|location| location.solidity()),
        Some(Solidity::Underfoot)
    );
    assert!(!burrowed.can_move() && !burrowed.can_attack());
    let [surfacing] = burrowed.morphs.as_slice() else {
        panic!("a burrowed swarmling has exactly one change of form");
    };
    assert_eq!(surfacing.into_type(), "swarmling");
    assert_eq!(surfacing.placement(), MorphPlacement::Nearby);
}

#[test]
fn burrow_is_raised_exactly_where_aimed_anywhere_seen_and_dug_in_anywhere() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    // Raised by the warren, it breaks ground on the aimed cell or not at all,
    // creep or none, wherever its side sees.
    let raise = registry
        .skill("raise_burrow")
        .and_then(|id| registry.skill_def(id))
        .expect("raise_burrow is registered");
    let SkillCaster::Entity {
        effect:
            EntityCastEffect::Summon {
                at,
                placement,
                landing,
                within,
                ..
            },
        ..
    } = &raise.caster
    else {
        panic!("raise_burrow is an entity summon");
    };
    // Any cell its side sees, however far from the warren.
    assert_eq!(
        *at,
        SummonAt::Ground {
            reach: Reach::Wherever
        }
    );
    assert_eq!(*landing, Landing::Sighted);
    assert_eq!(*placement, SummonPlacement::Exact);
    assert!(within.is_empty());
    // Dug in by a burrower, it stands wherever the burrower does.
    let burrow = registry.entity("burrow").expect("burrow is registered");
    assert!(burrow.field_placement.is_empty());
}

//
// ─── Pools ────────────────────────────────────────────────────────────────────
//

#[test]
fn vitality_drill_moves_pools_by_its_difference() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let drill = registry.player_buff_def(registry.player_buff("vitality_drill").unwrap());
    assert_eq!(
        drill.entity_modifiers,
        vec![EntityModifiers::PoolMaximums {
            modifiers: vec![EntityModifier {
                stat: EntityStatId::MAX_HEALTH,
                op: ModifierOp::FlatAdd,
                magnitude: FixedI64::from_num(10),
            }],
            pool_shift: PoolShift::Difference,
        }]
    );
    let blacksmith = registry.entity("blacksmith").unwrap();
    let research = registry.research("vitality_drill").unwrap();
    assert!(
        blacksmith
            .researcher
            .as_ref()
            .is_some_and(|researcher| researcher.can_research(research))
    );
}

#[test]
fn withering_keeps_its_victim_share() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let withering = registry.entity_buff_def(registry.entity_buff("withering").unwrap());
    assert_eq!(
        withering.effects,
        vec![EntityEffect::Modifiers(EntityModifiers::PoolMaximums {
            modifiers: vec![EntityModifier {
                stat: EntityStatId::MAX_HEALTH,
                op: ModifierOp::PercentAdd,
                magnitude: "-0.3".parse::<FixedI64>().unwrap(),
            }],
            pool_shift: PoolShift::Share
        })]
    );
    let shaman = registry.entity("shaman").unwrap();
    assert!(
        shaman
            .skills
            .contains(&registry.skill("withering").unwrap())
    );
}

#[test]
fn necromancer_off_blight_clamps_its_energy() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let necromancer = registry.entity("necromancer").unwrap();
    let drained = necromancer
        .field_effects
        .iter()
        .find(|effect| !effect.on(FieldSide::Outside).is_empty())
        .expect("the necromancer answers to the blight's absence");
    assert_eq!(
        drained.on(FieldSide::Outside),
        &[EntityEffect::Modifiers(EntityModifiers::PoolMaximums {
            modifiers: vec![EntityModifier {
                stat: EntityStatId::MAX_ENERGY,
                op: ModifierOp::PercentAdd,
                magnitude: "-0.5".parse::<FixedI64>().unwrap(),
            }],
            pool_shift: PoolShift::Clamp
        })]
    );
}

#[test]
fn swarm_growths_come_out_full_two_way_changes_keep_points_and_upgrades_keep_share() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    for def in registry.entities() {
        for transition in &def.morphs {
            // What the swarm grows through an interim form, an egg or a
            // cocoon, comes out whole.
            let swarm = def.race.as_deref() == Some("swarm");
            let hatched = swarm && transition.via_type().is_some();
            match transition.course() {
                MorphCourse::Direct { .. } => {}
                MorphCourse::Via {
                    enter_pool_carry,
                    interrupted,
                    ..
                } => {
                    let entered = if swarm {
                        PoolCarry::Full
                    } else {
                        PoolCarry::Shift(PoolShift::Share)
                    };
                    assert_eq!(
                        *enter_pool_carry,
                        [(PoolId::HEALTH, entered)].into(),
                        "{} enters",
                        def.name
                    );
                    assert_eq!(
                        *interrupted,
                        ViaInterrupted::Reverts([(PoolId::HEALTH, RevertCarry::Restore)].into()),
                        "{} gives back what it held when called off",
                        def.name
                    );
                }
            }
            // A change the destination can undo is the same unit in another
            // posture: lifting off, rooting, burrowing, digging in.
            let destination = registry
                .entity(transition.into_type())
                .expect("a change names a registered form");
            let two_way = destination
                .morphs
                .iter()
                .any(|back| back.into_type() == def.name);
            // Its points carry as they are, so both postures stand under the
            // same maximum.
            if two_way {
                assert!(
                    def.base_stat(EntityStatId::MAX_HEALTH).is_some(),
                    "{} has a health pool",
                    def.name
                );
                assert_eq!(
                    destination.base_stat(EntityStatId::MAX_HEALTH),
                    def.base_stat(EntityStatId::MAX_HEALTH),
                    "{} and {} share their maximum health",
                    def.name,
                    transition.into_type()
                );
            }
            let expected = match (hatched, two_way) {
                (true, _) => PoolCarry::Full,
                (false, true) => PoolCarry::Shift(PoolShift::Clamp),
                (false, false) => PoolCarry::Shift(PoolShift::Share),
            };
            // Health is always named, and every pool named lands alike.
            let landed: Vec<(PoolId, PoolCarry)> = transition.land_pool_carry().collect();
            assert!(
                landed.contains(&(PoolId::HEALTH, expected))
                    && landed.iter().all(|&(_, carry)| carry == expected),
                "{} into {}: {landed:?}",
                def.name,
                transition.into_type()
            );
        }
    }
}

//
// ─── Contact ──────────────────────────────────────────────────────────────────
//

#[test]
fn movers_declare_their_contact_precedence() {
    let registry = ferrets_demo_content::load().expect("demo content loads");
    let movement = |name: &str| {
        registry
            .entity(name)
            .and_then(|def| def.movement)
            .unwrap_or_else(|| panic!("'{name}' moves"))
    };

    // The tusker jostles every body at the default precedence the overlay
    // reads (`DEFAULT_PRECEDENCE`, 5), as the grunt ranks; Brannoch ranks at
    // 10 and jostles every body too; a boar ranks at 0, below them all, and
    // jostles nobody's bodies alone.
    assert_eq!(
        movement("grunt"),
        MovementDef::new(
            Precedence::Level(Quantity::from(ferrets_demo_content::DEFAULT_PRECEDENCE)),
            Relations::FRIENDLY | Relation::Neutral
        )
    );
    assert_eq!(
        movement("tusker"),
        MovementDef::new(
            Precedence::Level(Quantity::from(ferrets_demo_content::DEFAULT_PRECEDENCE)),
            Relations::EVERY
        )
    );
    assert_eq!(
        movement("brannoch"),
        MovementDef::new(Precedence::Level(Quantity::from(10)), Relations::EVERY)
    );
    assert_eq!(
        movement("boar"),
        MovementDef::new(
            Precedence::Level(Quantity::from(0)),
            Relation::Neutral.into()
        )
    );
}

//
// ─── Helpers ──────────────────────────────────────────────────────────────────
//

/// A berth point from decimal strings, in cells from the footprint's anchor.
fn berth(x: &str, y: &str) -> FixedVec2 {
    FixedVec2::new(signed_cells(x), signed_cells(y))
}

/// The shape the type named `name` plans with on `map`.
fn shape_of(registry: &ContentRegistry, map: &Map, name: &str) -> MoverShape {
    let form = registry
        .entity(name)
        .and_then(|def| Form::checked(def, map.movement_model()))
        .unwrap_or_else(|| panic!("'{name}' has a location"));
    entity_def::mover_shape(registry, form)
}

/// Whether `def` refuses to stand on the named field.
fn forbids(registry: &ContentRegistry, def: &EntityTypeDef, field: &str) -> bool {
    let refused = registry.field(field).expect("field is registered");
    def.field_placement.iter().any(
        |placement| matches!(placement, FieldPlacement::Forbids { field } if *field == refused),
    )
}

/// The registered field definition of the named field.
fn field_def(registry: &ContentRegistry, name: &str) -> FieldDef {
    let field = registry
        .field(name)
        .unwrap_or_else(|| panic!("field '{name}' is registered"));
    *registry.field_def(field)
}

/// What the named entity-cast skill does at its aim.
fn skill_effect(registry: &ContentRegistry, name: &str) -> EntityCastEffect {
    let skill = registry
        .skill(name)
        .unwrap_or_else(|| panic!("skill '{name}' is registered"));
    let def = registry
        .skill_def(skill)
        .expect("handle came from this registry");
    let SkillCaster::Entity { effect, .. } = &def.caster else {
        panic!("'{name}' is cast by an entity");
    };
    effect.clone()
}

/// Whether any registered type raises or trains the named one.
fn produced(registry: &ContentRegistry, name: &str) -> bool {
    registry.entities().any(|def| {
        def.builder
            .as_ref()
            .is_some_and(|builder| builder.can_build(name))
            || def
                .trainer
                .as_ref()
                .is_some_and(|trainer| trainer.can_train(name))
    })
}

/// A fixed-point value parsed from decimal digits.
fn fixed(text: &str) -> FixedU64 {
    text.parse()
        .unwrap_or_else(|_| panic!("'{text}' is a value"))
}

/// A signed fixed-point value parsed from decimal digits.
fn signed_cells(text: &str) -> FixedI64 {
    text.parse()
        .unwrap_or_else(|_| panic!("'{text}' is an offset in cells"))
}
