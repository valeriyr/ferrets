//! The demo's embedded AI script: it loads against the demo content and, in a
//! headless game, builds its economy and army.

mod utils;

use bevy::prelude::*;
use ferrets_bevy_plugin::{SimulationPlugin, ai::AiPlugin};
use ferrets_content::registry::ContentRegistry;
use ferrets_demo::{
    ai::{
        self, conclave_ai, elves_ai, human_ai, install_demo_ai, orc_ai, swarm_ai, terran_ai,
        undead_ai,
    },
    content::CONTENT,
    map, ruleset, setup,
};
use ferrets_math::FixedU64;
use ferrets_script::{
    ai::view::content::ContentView,
    content,
    engine::{ScriptEngine, lua::LuaEngine},
};
use ferrets_simulation::{
    components::{
        entity_info::EntityInfoComponent, location::LocationComponent, owner::OwnerComponent,
    },
    map::Map,
    movement_model::MovementModel,
    player_research::PlayerResearch,
    session::{
        GameSession, ai_detection::AiDetection, ai_hosting::AiHosting, ai_vision::AiVision,
        authority::Authority, drop_policy::DropPolicy, finish_policy::FinishPolicy,
        local_role::LocalRole, player_id::PlayerId, player_slot::PlayerSlot,
        player_type::PlayerType,
    },
    spawn,
};

#[test]
fn ai_scripts_load() {
    let registry = content::load(&LuaEngine, CONTENT).expect("demo content");
    let content = ContentView::from_registry(&registry, MovementModel::Continuous);

    for script in [
        human_ai(),
        orc_ai(),
        swarm_ai(),
        conclave_ai(),
        elves_ai(),
        terran_ai(),
        undead_ai(),
    ] {
        let runtime = LuaEngine.load_ai(&script, &content).expect("demo ai loads");
        assert_eq!(runtime.period(), 20);
    }
}

#[test]
fn demo_seats_carry_what_their_brains_declare() {
    let registry = content::load(&LuaEngine, CONTENT).expect("demo content");

    // Every demo brain plays fair: fog-limited, detecting through its
    // detectors — and the seat the lobby builds for a race says exactly that.
    for race in [
        "human", "orc", "swarm", "conclave", "elves", "terran", "undead",
    ] {
        assert_eq!(
            ai::race_senses(race, &registry, MovementModel::Continuous),
            (AiVision::Filtered, AiDetection::Detectors),
            "{race}"
        );
    }
    assert_eq!(
        ai::environment_senses(&registry, MovementModel::Continuous),
        (AiVision::Filtered, AiDetection::Detectors)
    );
}

#[test]
fn field_races_ai_build_economy_and_army() {
    let slots = vec![
        // An idle human for the waves to march on.
        PlayerSlot::occupied(0, PlayerType::Human, Some("human"), None),
        PlayerSlot::occupied(
            1,
            PlayerType::Ai {
                vision: AiVision::Filtered,
                detection: AiDetection::Detectors,
            },
            Some("swarm"),
            Some(1),
        ),
        PlayerSlot::occupied(
            2,
            PlayerType::Ai {
                vision: AiVision::Filtered,
                detection: AiDetection::Detectors,
            },
            Some("conclave"),
            Some(1),
        ),
        PlayerSlot::free(3),
    ];
    let mut app = App::new();
    app.add_plugins(SimulationPlugin::new(
        GameSession::configured(
            LocalRole::Player(0),
            slots,
            map::NAME,
            Authority::Host {
                ai_hosting: AiHosting::Replicated,
            },
            DropPolicy::Automatic,
            FinishPolicy::Endless,
            ruleset::demo(),
        ),
        map::build(),
    ));
    app.add_plugins(AiPlugin);
    {
        let world = app.world_mut();
        *world.resource_mut::<ContentRegistry>() =
            content::load(&LuaEngine, CONTENT).expect("demo content");
        setup::spawn_demo_scene(world);
        let model = world.resource::<Map>().movement_model();
        install_demo_ai(world, model);
    }

    for _ in 0..7000 {
        app.world_mut().run_schedule(FixedUpdate);
    }

    let world = app.world_mut();
    // The swarm's structures are drones that changed: the pit the swarmlings
    // come from, a tumor walking the creep out — with the hatchery grown into
    // a hive, an overlord grown for headroom and the drone line kept topped
    // up behind them. Every count is what the seven thousand ticks above
    // produce, which the lockstep sim reproduces exactly.
    assert_eq!(count_owned(world, 1, "spawning_pit"), 1);
    assert_eq!(count_owned(world, 1, "hive"), 1);
    assert_eq!(count_owned(world, 1, "overlord"), 3);
    assert_eq!(count_owned(world, 1, "tumor"), 1);
    assert_eq!(count_owned(world, 1, "swarmling"), 16);
    // Counted together: one part way through its growth is still a ravager
    // the brain paid for.
    assert_eq!(
        count_owned(world, 1, "ravager") + count_owned(world, 1, "cocoon"),
        2
    );
    assert_eq!(count_owned(world, 1, "drone"), 5);
    // The conclave's structures warped in on their own after a probe placed
    // them: the gateway in the nexus's power, a pylon, the cannon. One
    // observer is trained once two zealots stand, in a zealot's place.
    assert_eq!(count_owned(world, 2, "gateway"), 1);
    assert_eq!(count_owned(world, 2, "pylon"), 3);
    assert_eq!(count_owned(world, 2, "photon_cannon"), 1);
    assert_eq!(count_owned(world, 2, "observer"), 1);
    assert_eq!(count_owned(world, 2, "zealot"), 15);
    assert_eq!(count_owned(world, 2, "probe"), 5);
}

#[test]
fn elves_ai_builds_economy_and_army() {
    let slots = vec![
        PlayerSlot::occupied(0, PlayerType::Human, Some("human"), None),
        PlayerSlot::occupied(
            1,
            PlayerType::Ai {
                vision: AiVision::Filtered,
                detection: AiDetection::Detectors,
            },
            Some("elves"),
            Some(1),
        ),
        PlayerSlot::free(2),
        PlayerSlot::free(3),
    ];
    let mut app = App::new();
    app.add_plugins(SimulationPlugin::new(
        GameSession::configured(
            LocalRole::Player(0),
            slots,
            map::NAME,
            Authority::Host {
                ai_hosting: AiHosting::Replicated,
            },
            DropPolicy::Automatic,
            FinishPolicy::Endless,
            ruleset::demo(),
        ),
        map::build(),
    ));
    app.add_plugins(AiPlugin);
    {
        let world = app.world_mut();
        *world.resource_mut::<ContentRegistry>() =
            content::load(&LuaEngine, CONTENT).expect("demo content");
        setup::spawn_demo_scene(world);
        let model = world.resource::<Map>().movement_model();
        install_demo_ai(world, model);
    }

    for _ in 0..7000 {
        app.world_mut().run_schedule(FixedUpdate);
    }

    let world = app.world_mut();
    // The mine was entangled first; wisps drifting round its rim and one in a tree
    // paid for the ancient the huntresses come from and a well for headroom,
    // each a wisp spent; the worker line is kept topped up behind them, with
    // nothing ever stored.
    assert_eq!(count_owned(world, 1, "entangled_mine"), 1);
    assert_eq!(count_owned(world, 1, "ancient_of_war"), 1);
    // The one protector, rooted: the elves' detector.
    assert_eq!(count_owned(world, 1, "ancient_protector"), 1);
    assert_eq!(count_owned(world, 1, "moon_well"), 3);
    assert_eq!(count_owned(world, 1, "huntress"), 24);
    assert_eq!(count_owned(world, 1, "wisp"), 4);
}

#[test]
fn terran_ai_builds_economy_and_army() {
    let slots = vec![
        PlayerSlot::occupied(0, PlayerType::Human, Some("human"), None),
        PlayerSlot::occupied(
            1,
            PlayerType::Ai {
                vision: AiVision::Filtered,
                detection: AiDetection::Detectors,
            },
            Some("terran"),
            Some(1),
        ),
        PlayerSlot::free(2),
        PlayerSlot::free(3),
    ];
    let mut app = App::new();
    app.add_plugins(SimulationPlugin::new(
        GameSession::configured(
            LocalRole::Player(0),
            slots,
            map::NAME,
            Authority::Host {
                ai_hosting: AiHosting::Replicated,
            },
            DropPolicy::Automatic,
            FinishPolicy::Endless,
            ruleset::demo(),
        ),
        map::build(),
    ));
    app.add_plugins(AiPlugin);
    {
        let world = app.world_mut();
        *world.resource_mut::<ContentRegistry>() =
            content::load(&LuaEngine, CONTENT).expect("demo content");
        setup::spawn_demo_scene(world);
        let model = world.resource::<Map>().movement_model();
        install_demo_ai(world, model);
    }

    for _ in 0..7000 {
        app.world_mut().run_schedule(FixedUpdate);
    }

    let world = app.world_mut();
    // The refinery went up over the nearest seam first — without it no SCV
    // draws gold at all — and the SCVs worked it; the barracks followed
    // for marines, then the factory with a tech lab docked to it — which is
    // what would let a tank be trained — the station on the command
    // center, and one missile turret once the factory stood, whose price is
    // five marines the line does not get to. Whether it gets as far as a
    // tank is not asserted; that the lab docked to the factory unlocks one is
    // `annex_tests`' to say.
    assert_eq!(count_owned(world, 1, "refinery"), 1);
    assert_eq!(count_owned(world, 1, "barracks"), 1);
    assert_eq!(count_owned(world, 1, "factory"), 1);
    assert_eq!(count_owned(world, 1, "tech_lab"), 1);
    assert_eq!(count_owned(world, 1, "comsat_station"), 1);
    assert_eq!(count_owned(world, 1, "missile_turret"), 1);
    assert_eq!(count_owned(world, 1, "marine"), 17);
    // The brain's own worker cap, reached and held: MAX_WORKERS is five.
    assert_eq!(count_owned(world, 1, "scv"), 5);
}

#[test]
fn undead_ai_builds_economy_and_army() {
    let slots = vec![
        PlayerSlot::occupied(0, PlayerType::Human, Some("human"), None),
        PlayerSlot::occupied(
            1,
            PlayerType::Ai {
                vision: AiVision::Filtered,
                detection: AiDetection::Detectors,
            },
            Some("undead"),
            Some(1),
        ),
        PlayerSlot::free(2),
        PlayerSlot::free(3),
    ];
    let mut app = App::new();
    app.add_plugins(SimulationPlugin::new(
        GameSession::configured(
            LocalRole::Player(0),
            slots,
            map::NAME,
            Authority::Host {
                ai_hosting: AiHosting::Replicated,
            },
            DropPolicy::Automatic,
            FinishPolicy::Endless,
            ruleset::demo(),
        ),
        map::build(),
    ));
    app.add_plugins(AiPlugin);
    {
        let world = app.world_mut();
        *world.resource_mut::<ContentRegistry>() =
            content::load(&LuaEngine, CONTENT).expect("demo content");
        setup::spawn_demo_scene(world);
        let model = world.resource::<Map>().movement_model();
        install_demo_ai(world, model);
    }

    for _ in 0..7000 {
        app.world_mut().run_schedule(FixedUpdate);
    }

    let world = app.world_mut();
    // The haunted mine went up over the nearest seam first — an acolyte works
    // its rim and nothing else — with acolytes seated round it; the crypt
    // followed for ghouls, which cut the wood the rest of the base is paid
    // for, and a ziggurat fed the headroom. Whether it gets as far as a
    // necromancer is not asserted: that depends on how the fighting goes.
    assert_eq!(count_owned(world, 1, "haunted_mine"), 1);
    assert_eq!(count_owned(world, 1, "crypt"), 1);
    // Two ziggurats fed the headroom; once the second stood, the first was
    // hardened into the spirit tower that sees through cloaks.
    assert_eq!(count_owned(world, 1, "ziggurat"), 1);
    assert_eq!(count_owned(world, 1, "spirit_tower"), 1);
    assert_eq!(count_owned(world, 1, "ghoul"), 25);
    // And the hall grew: the temple, and every necromancer behind it, is
    // gated on a hall past the necropolis, so a brain that never grows one
    // reserves for a temple it can never raise.
    // A hall wears exactly one of its forms at a time, so the three of them
    // count one between them.
    assert_eq!(
        count_owned(world, 1, "halls_of_the_dead")
            + count_owned(world, 1, "halls_of_the_dead_rising")
            + count_owned(world, 1, "black_citadel"),
        1,
        "the undead brain never grew its hall past the necropolis"
    );
    // The brain's own worker cap, reached and held: MAX_WORKERS is five.
    assert_eq!(count_owned(world, 1, "acolyte"), 5);
}

#[test]
fn ai_builds_economy_and_army() {
    let slots = vec![
        // An idle human, so the allied AIs have something to march on — the
        // wave crossing the map is the traversal this test also verifies.
        PlayerSlot::occupied(0, PlayerType::Human, Some("human"), None),
        PlayerSlot::occupied(
            1,
            PlayerType::Ai {
                vision: AiVision::Filtered,
                detection: AiDetection::Detectors,
            },
            Some("human"),
            Some(1),
        ),
        PlayerSlot::occupied(
            2,
            PlayerType::Ai {
                vision: AiVision::Filtered,
                detection: AiDetection::Detectors,
            },
            Some("orc"),
            Some(1),
        ),
        PlayerSlot::free(3),
    ];
    let mut app = App::new();
    app.add_plugins(SimulationPlugin::new(
        GameSession::configured(
            LocalRole::Player(0),
            slots,
            map::NAME,
            Authority::Host {
                ai_hosting: AiHosting::Replicated,
            },
            DropPolicy::Automatic,
            FinishPolicy::Endless,
            ruleset::demo(),
        ),
        map::build(),
    ));
    app.add_plugins(AiPlugin);
    {
        let world = app.world_mut();
        *world.resource_mut::<ContentRegistry>() =
            content::load(&LuaEngine, CONTENT).expect("demo content");
        setup::spawn_demo_scene(world);
        let model = world.resource::<Map>().movement_model();
        install_demo_ai(world, model);
    }

    // 350 seconds of game time — the 96×96 map's longer walks stretch the
    // opening: the worker lines are trained, the production buildings stand,
    // each race's tech is researched — the human forge and the mortars it
    // unlocks, the orc ritual and the shamans it unlocks — and soldiers are
    // mustering.
    for _ in 0..7000 {
        app.world_mut().run_schedule(FixedUpdate);
    }

    let world = app.world_mut();
    assert_eq!(world.resource::<GameSession>().tick(), 7000);
    assert_eq!(count_owned(world, 1, "peasant"), 5);
    assert_eq!(count_owned(world, 2, "peon"), 5);
    assert_eq!(count_owned(world, 1, "training_camp"), 1);
    assert_eq!(count_owned(world, 2, "war_camp"), 1);
    assert_eq!(count_owned(world, 1, "blacksmith"), 1);
    // The one bunker the human brain raises: its detector.
    assert_eq!(count_owned(world, 1, "bunker"), 1);
    assert_eq!(count_owned(world, 1, "archer"), 8);
    assert_eq!(count_owned(world, 1, "mortar"), 2);
    // Two watch towers and one hardening come out of the same gold as the
    // grunts, so the army is five.
    assert_eq!(count_owned(world, 2, "grunt"), 5);
    assert_eq!(count_owned(world, 2, "shaman"), 2);
    // The orc siege line: the works that requires the camp, and the pair of
    // wagons it trains — the demo's turreted mover.
    assert_eq!(count_owned(world, 2, "siege_works"), 1);
    assert_eq!(count_owned(world, 2, "war_wagon"), 2);
    // Two watch towers raised: one kept as the detector, the other hardened
    // into the guard tower once the pair stood.
    assert_eq!(count_owned(world, 2, "watch_tower"), 1);
    assert_eq!(count_owned(world, 2, "guard_tower"), 1);
    for (player, research) in [(1, "iron_weapons"), (2, "frenzy_ritual")] {
        let id = world
            .resource::<ContentRegistry>()
            .research(research)
            .expect("research defined");
        assert!(
            world.resource::<PlayerResearch>().is_completed(player, id),
            "player {player} researched {research}"
        );
    }

    // The mustered wave marched on the idle player across the map — through
    // a river ford — so the army traverses the large map instead of stalling
    // at the choke points.
    let crossed = world
        .query::<(&EntityInfoComponent, &OwnerComponent, &LocationComponent)>()
        .iter(world)
        .any(|(info, owner, location)| {
            owner.player() == 1
                && info.type_name() == "archer"
                && location.position.x < FixedU64::from_num(48)
        });
    assert!(crossed, "the wave must cross the map's rivers");
}

#[test]
fn boss_mans_its_fleet_and_defends_lake() {
    // One idle human plus the boss slot the demo map's fleet belongs to.
    let slots = vec![
        PlayerSlot::occupied(0, PlayerType::Human, Some("human"), None),
        PlayerSlot::free(1),
        PlayerSlot::free(2),
        PlayerSlot::free(3),
        PlayerSlot::environment(map::BOSS, AiVision::Filtered, AiDetection::Detectors),
    ];
    let mut app = App::new();
    app.add_plugins(SimulationPlugin::new(
        GameSession::configured(
            LocalRole::Player(0),
            slots,
            map::NAME,
            Authority::Host {
                ai_hosting: AiHosting::Replicated,
            },
            DropPolicy::Automatic,
            FinishPolicy::Endless,
            ruleset::demo(),
        ),
        map::build(),
    ));
    app.add_plugins(AiPlugin);
    {
        let world = app.world_mut();
        *world.resource_mut::<ContentRegistry>() =
            content::load(&LuaEngine, CONTENT).expect("demo content");
        setup::spawn_demo_scene(world);
        let model = world.resource::<Map>().movement_model();
        install_demo_ai(world, model);
    }

    // A lone archer strays to the lake shore, within a ship's aggro range.
    utils::create_entity(app.world_mut(), "archer", utils::cell(40, 42), Some(0))
        .expect("shore archer");

    for _ in 0..1000 {
        app.world_mut().run_schedule(FixedUpdate);
    }

    let world = app.world_mut();
    // The ships shelled the stray archer, and the fortress trained the fleet
    // up to the brain's cap of four — ships are free, so the boss's empty
    // stockpile never blocks production.
    assert_eq!(count_owned(world, 0, "archer"), 0);
    assert_eq!(count_owned(world, map::BOSS, "ship"), 4);
    assert_eq!(count_owned(world, map::BOSS, "sea_fortress"), 1);
    // The boss neither ends the game nor gets eliminated.
    let session = world.resource::<GameSession>();
    assert_eq!(session.result(), None);
    assert!(
        !session.is_player_eliminated(map::BOSS),
        "an environment seat is out of the running, not out of the game"
    );

    // Two ships sink; the fortress rebuilds the fleet — free production keeps
    // running, not just the opening batch.
    let sunk: Vec<Entity> = world
        .query::<(Entity, &EntityInfoComponent, &OwnerComponent)>()
        .iter(world)
        .filter(|(_, info, owner)| info.type_name() == "ship" && owner.player() == map::BOSS)
        .map(|(entity, _, _)| entity)
        .take(2)
        .collect();
    for ship in sunk {
        spawn::destroy_entity(world, ship);
    }
    for _ in 0..600 {
        app.world_mut().run_schedule(FixedUpdate);
    }
    assert_eq!(count_owned(app.world_mut(), map::BOSS, "ship"), 4);
}

#[test]
fn ai_economy_runs_under_continuous_movement() {
    let slots = vec![
        PlayerSlot::occupied(0, PlayerType::Human, Some("human"), None),
        PlayerSlot::occupied(
            1,
            PlayerType::Ai {
                vision: AiVision::Filtered,
                detection: AiDetection::Detectors,
            },
            Some("human"),
            Some(1),
        ),
        PlayerSlot::occupied(
            2,
            PlayerType::Ai {
                vision: AiVision::Filtered,
                detection: AiDetection::Detectors,
            },
            Some("orc"),
            Some(1),
        ),
        PlayerSlot::free(3),
    ];
    let mut data = map::data();
    data.set_movement_model(MovementModel::Continuous);
    let registry = content::load(&LuaEngine, CONTENT).expect("demo content");
    let game_map = Map::from_data(&data, &registry);

    let mut app = App::new();
    app.add_plugins(SimulationPlugin::new(
        GameSession::configured(
            LocalRole::Player(0),
            slots,
            map::NAME,
            Authority::Host {
                ai_hosting: AiHosting::Replicated,
            },
            DropPolicy::Automatic,
            FinishPolicy::Endless,
            ruleset::demo(),
        ),
        game_map,
    ));
    app.add_plugins(AiPlugin);
    {
        let world = app.world_mut();
        *world.resource_mut::<ContentRegistry>() =
            content::load(&LuaEngine, CONTENT).expect("demo content");
        setup::spawn_demo_scene(world);
        let model = world.resource::<Map>().movement_model();
        install_demo_ai(world, model);
    }

    for _ in 0..5000 {
        app.world_mut().run_schedule(FixedUpdate);
    }

    // The same opening plays out on free positions and pushing: the worker
    // lines are trained, the production buildings stand, and army units
    // muster.
    let world = app.world_mut();
    assert_eq!(count_owned(world, 1, "peasant"), 5);
    assert_eq!(count_owned(world, 2, "peon"), 5);
    assert_eq!(count_owned(world, 1, "training_camp"), 1);
    assert_eq!(count_owned(world, 2, "war_camp"), 1);
    assert_eq!(count_owned(world, 1, "archer"), 6);
}

//
// ─── Helpers ─────────────────────────────────────────────────────────────────
//

fn count_owned(world: &mut World, player: PlayerId, type_name: &str) -> usize {
    world
        .query::<(&EntityInfoComponent, &OwnerComponent)>()
        .iter(world)
        .filter(|(info, owner)| info.type_name() == type_name && owner.player() == player)
        .count()
}
