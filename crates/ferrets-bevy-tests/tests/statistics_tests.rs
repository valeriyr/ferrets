//! Statistics: what each player's tally counts, and what each tick announces.

mod utils;

use bevy::prelude::{App, FixedLast, IntoScheduleConfigs, Res};

use ferrets_bevy::{
    GameSet,
    content::{pool::PoolInitial, pool_def::PoolId, price},
    geometry::cell_pos::CellPos,
    math::FixedU64,
    simulation::{
        command::SkillTarget,
        components::stance::Stance,
        events::{DeathCause, EventRecord, SimulationEvent, SpawnCause, SpendCause},
        session::{GameSession, player_id::PlayerId},
        simulation_id::SimulationId,
        statistics::Statistics,
    },
};

use utils::{announced, conclave, human, orc, shared, swarm, undead};

//
// ─── What the tick announces ──────────────────────────────────────────────────
//

#[test]
fn placing_entity_announces_spawn() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "peasant", 5, 5, 0);
    let app = utils::game(map, &[]);
    let peasant = utils::entity(&app, 0, "peasant");

    // The map's placements are announced before the session's first tick.
    assert!(
        app.world()
            .resource::<EventRecord>()
            .events()
            .iter()
            .any(|event| matches!(
                event,
                SimulationEvent::EntitySpawned {
                    entity,
                    owner: Some(0),
                    cause: SpawnCause::Placed,
                    ..
                } if *entity == peasant
            ))
    );
}

#[test]
fn announcements_last_only_their_own_tick() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "peasant", 5, 5, 0);
    let mut app = utils::game(map, &[]);

    // What the placements announced is retired with the first tick, which
    // itself announces nothing: the peasant stands idle.
    let empty = |app: &App| app.world().resource::<EventRecord>().events().is_empty();
    utils::pin!(app, 1, empty(&app), false => true);
}

#[test]
fn game_systems_see_tick_announcements_after_tally_and_before_clearing() {
    let mut app = grunt_and_wounded_peasant(1);
    let grunt = utils::entity(&app, 1, "grunt");
    let peasant = utils::entity(&app, 0, "peasant");
    let peasant_type = utils::entity_type_id(&app, "peasant");

    let landed = utils::send(
        &mut app,
        1,
        vec![utils::select(grunt), utils::attack(peasant, true)],
    );
    let fell = utils::done_at(landed, orc::GRUNT_DAMAGE_POINT);

    // A system in the game's slot sees the peasant's death in the record on
    // the tick the blow fells it, and the kill already tallied for it. It
    // checks on every tick the death is in the record, so a death left there
    // into a later tick fails it too.
    app.add_systems(
        FixedLast,
        (move |session: Res<GameSession>,
               record: Res<EventRecord>,
               statistics: Res<Statistics>| {
            let died = record.events().iter().any(|event| {
                matches!(event, SimulationEvent::EntityDied { entity, .. } if *entity == peasant)
            });
            if died {
                assert_eq!(session.tick(), fell);
                assert_eq!(statistics.player(1).killed(peasant_type), 1);
            }
        })
        .in_set(GameSet),
    );

    // The slot sees the death announced on that very tick, so the check
    // above ran.
    utils::pin!(
        app,
        fell,
        announced::died(&app),
        vec![] => vec![(peasant, Some(0), DeathCause::Killed { by: grunt, by_owner: Some(1) })]
    );
}

//
// ─── Production ───────────────────────────────────────────────────────────────
//

#[test]
fn trained_unit_counts_toward_production_and_its_price_toward_spending() {
    let mut app = town_hall(&[(0, "gold", 50)]);
    let hall = utils::entity(&app, 0, "town_hall");

    // The whole price is spent the tick the order lands, and the peasant is
    // produced the tick it is out, announced as out of the hall for player 0.
    let landed = utils::send(&mut app, 0, vec![utils::train(hall, "peasant")]);
    utils::pin!(app, landed, utils::spent(&app, 0, "gold"), 0 => 50);
    utils::pin!(
        app,
        utils::done_at(landed, human::PEASANT_TICKS),
        (utils::produced(&app, 0, "peasant"), announced::trained(&app).len()),
        (0, 0) => (1, 1)
    );
    let peasant = utils::entity(&app, 0, "peasant");
    assert_eq!(announced::trained(&app), vec![(peasant, Some(0), hall)]);
}

#[test]
fn placed_entity_does_not_count_toward_production() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "peasant", 5, 5, 0);
    let mut app = utils::game(map, &[]);

    // What the map handed player 0 was not produced by it.
    utils::run_until(&mut app, 1);
    assert_eq!(utils::produced(&app, 0, "peasant"), 0);
}

#[test]
fn morphing_does_not_count_toward_production() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "watch_tower", 10, 10, 0);
    let mut app = utils::game(map, &[(0, "gold", 80), (0, "wood", 20)]);
    announced::record(&mut app);
    let tower = utils::entity(&app, 0, "watch_tower");
    let watch_tower = utils::entity_type_id(&app, "watch_tower");
    let guard_tower = utils::entity_type_id(&app, "guard_tower");

    // The upgrade is paid the tick the order lands.
    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(tower), utils::morph("guard_tower", true)],
    );
    utils::pin!(
        app,
        landed,
        utils::spent_each(&app, 0, utils::GOLD_AND_WOOD),
        [0, 0] => [80, 20]
    );

    // It is done on its last tick, announced as the same body changing form.
    // It is the watch tower in a new form, not something made, so neither
    // form counts, even on the tick it changes — a form that toggles would
    // count every switch.
    utils::pin!(
        app,
        utils::done_at(landed, orc::GUARD_TOWER_UPGRADE_TICKS),
        announced::morphed(&app),
        vec![] => vec![(tower, watch_tower, guard_tower)]
    );
    assert_eq!(
        (
            utils::produced(&app, 0, "watch_tower"),
            utils::produced(&app, 0, "guard_tower")
        ),
        (0, 0)
    );
}

#[test]
fn risen_building_counts_toward_production_naming_founder_and_finisher() {
    let mut app = peasant_beside_site();
    let peasant = utils::entity(&app, 0, "peasant");

    // The site is founded the tick the order lands, its spawn naming the
    // peasant that placed it; it is no production yet.
    let founded = utils::send(
        &mut app,
        0,
        vec![utils::build(peasant, "farm", 10, 10, true)],
    );
    utils::pin!(app, founded, announced::founded(&app).len(), 0 => 1);
    let site = utils::entity(&app, 0, "farm");
    assert_eq!(announced::founded(&app), vec![(site, peasant)]);
    assert_eq!(utils::produced(&app, 0, "farm"), 0);

    // It counts the tick it has risen, the rise announced once, for player 0
    // and naming the peasant that finished the work.
    utils::pin!(
        app,
        utils::risen_at(founded, human::FARM_RISE_TICKS),
        (utils::produced(&app, 0, "farm"), announced::risen(&app)),
        (0, vec![]) => (1, vec![(site, Some(0), peasant)])
    );
}

#[test]
fn canceled_site_is_neither_production_nor_loss() {
    let mut app = peasant_beside_site();
    let peasant = utils::entity(&app, 0, "peasant");
    let founded = utils::send(
        &mut app,
        0,
        vec![utils::build(peasant, "farm", 10, 10, true)],
    );
    utils::run_until(&mut app, founded);
    let site = utils::entity(&app, 0, "farm");

    // Given up on, the site's death is announced the tick the cancel lands,
    // as player 0's site canceled.
    let canceled = utils::send(&mut app, 0, vec![utils::cancel_build(site)]);
    utils::pin!(
        app,
        canceled,
        announced::died(&app),
        vec![] => vec![(site, Some(0), DeathCause::Canceled)]
    );

    // A site given up on was never a finished building, and nobody lost it.
    utils::run_until(&mut app, utils::risen_at(founded, human::FARM_RISE_TICKS));
    assert_eq!(
        (
            utils::produced(&app, 0, "farm"),
            utils::lost(&app, 0, "farm"),
            utils::killed(&app, 1, "farm")
        ),
        (0, 0, 0)
    );
}

//
// ─── Losses and kills ─────────────────────────────────────────────────────────
//

#[test]
fn killed_entity_counts_as_loss_for_owner_and_kill_for_attacker() {
    let mut app = grunt_and_wounded_peasant(1);
    let grunt = utils::entity(&app, 1, "grunt");
    let peasant = utils::entity(&app, 0, "peasant");

    // Player 1's grunt fells player 0's peasant with its first blow, 10 to
    // its 5: a loss for player 0, a kill for player 1, the death announced
    // as a kill by player 1's grunt.
    let landed = utils::send(
        &mut app,
        1,
        vec![utils::select(grunt), utils::attack(peasant, true)],
    );
    utils::pin!(
        app,
        utils::done_at(landed, orc::GRUNT_DAMAGE_POINT),
        (
            utils::lost(&app, 0, "peasant"),
            utils::killed(&app, 1, "peasant"),
            announced::died(&app)
        ),
        (0, 0, vec![])
            => (1, 1, vec![(peasant, Some(0), DeathCause::Killed { by: grunt, by_owner: Some(1) })])
    );
}

#[test]
fn killing_own_entity_counts_loss_without_crediting_kill() {
    let mut app = grunt_and_wounded_peasant(0);
    let grunt = utils::entity(&app, 0, "grunt");
    let peasant = utils::entity(&app, 0, "peasant");

    // Felling its own peasant is player 0's loss and earns it no kill.
    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(grunt), utils::attack(peasant, true)],
    );
    utils::pin!(
        app,
        utils::done_at(landed, orc::GRUNT_DAMAGE_POINT),
        (utils::lost(&app, 0, "peasant"), utils::killed(&app, 0, "peasant")),
        (0, 0) => (1, 0)
    );
}

#[test]
fn owner_change_is_neither_production_loss_nor_kill() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement_with_pools(
        &mut map,
        "binder",
        5,
        5,
        0,
        &[("energy", PoolInitial::Full)],
    );
    utils::add_placement(&mut map, "grunt", 8, 5, 1);
    let mut app = utils::game(map, &[]);
    announced::record(&mut app);
    let binder = utils::entity(&app, 0, "binder");
    let domination = utils::skill_id(&app, "domination");
    let grunt = utils::entity(&app, 1, "grunt");

    // Domination takes player 1's grunt for player 0 the tick it lands,
    // announced naming the binder that took it.
    let cast = utils::send(
        &mut app,
        0,
        vec![utils::use_skill_on(
            binder,
            domination,
            SkillTarget::Entity(grunt),
        )],
    );
    utils::pin!(
        app,
        cast,
        announced::owner_changed(&app),
        vec![] => vec![(grunt, Some(1), 0, binder)]
    );

    // What changed hands was already on the map: it was made by nobody here,
    // and lost and taken by nobody.
    assert_eq!(
        (
            utils::produced(&app, 0, "grunt"),
            utils::killed(&app, 0, "grunt"),
            utils::produced(&app, 1, "grunt"),
            utils::lost(&app, 1, "grunt")
        ),
        (0, 0, 0, 0)
    );
}

#[test]
fn decayed_building_is_loss_credited_to_nobody() {
    let mut map = utils::field_map(32, 32);
    // A supply depot under 34% of its health burns, draining 0.15 a
    // tick, so its last point runs out on the seventh.
    utils::add_placement_with_health(&mut map, "supply_depot", 10, 10, 0, 1);
    let mut app = utils::game(map, &[]);
    announced::record(&mut app);
    let depot = utils::entity(&app, 0, "supply_depot");

    // It dies of decay: its owner lost it, and nobody took it.
    utils::pin!(
        app,
        7,
        (
            announced::died(&app),
            utils::lost(&app, 0, "supply_depot"),
            utils::killed(&app, 1, "supply_depot")
        ),
        (vec![], 0, 0) => (vec![(depot, Some(0), DeathCause::Decayed)], 1, 0)
    );
}

#[test]
fn expired_summon_is_no_loss() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "hatchling", 5, 5, 0);
    let mut app = utils::game(map, &[]);
    announced::record(&mut app);
    let hatchling = utils::entity(&app, 0, "hatchling");

    // The hatchling's life runs out, and it dies of expiry, not of damage or
    // decay.
    utils::pin!(
        app,
        swarm::HATCHLING_LIFETIME_TICKS,
        announced::died(&app),
        vec![] => vec![(hatchling, Some(0), DeathCause::Expired)]
    );

    // A summon whose time ran out was never a unit to lose.
    assert_eq!(utils::lost(&app, 0, "hatchling"), 0);
}

#[test]
fn depleted_source_is_neither_loss_nor_kill() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "town_hall", 10, 10, 0);
    utils::add_neutral(&mut map, "tree", 14, 10, 5);
    utils::add_placement(&mut map, "peasant", 14, 11, 0);
    let mut app = utils::game(map, &[]);
    announced::record(&mut app);
    let peasant = utils::entity(&app, 0, "peasant");
    let tree = utils::neutral(&app, "tree");

    // Standing beside it, the peasant chops the tree's last five wood from
    // the tick its order lands, and the tree falls the tick it is done:
    // running dry is announced as depletion, and felling it is nobody's kill.
    let sent = utils::send(
        &mut app,
        0,
        vec![utils::select(peasant), utils::send_to(tree, true)],
    );
    utils::pin!(
        app,
        utils::done_at(sent, shared::WORKER_GATHER_TICKS),
        announced::died(&app),
        vec![] => vec![(tree, None, DeathCause::Depleted)]
    );
    assert_eq!(
        (
            utils::killed(&app, 0, "tree"),
            utils::lost(&app, 0, "tree"),
            utils::lost(&app, 1, "tree")
        ),
        (0, 0, 0)
    );
}

#[test]
fn attacker_killed_before_its_shell_lands_keeps_kill_and_damage() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement_with_health(&mut map, "mortar", 5, 5, 0, 5);
    utils::add_placement_with_health(&mut map, "peasant", 11, 5, 1, 10);
    utils::add_placement(&mut map, "grunt", 5, 11, 1);
    let mut app = utils::game(map, &[]);
    announced::record(&mut app);
    let mortar = utils::entity(&app, 0, "mortar");
    let peasant = utils::entity(&app, 1, "peasant");
    let grunt = utils::entity(&app, 1, "grunt");

    // Holding fire so it shoots only what it is told to, the mortar fires a
    // shell at the peasant six cells off on its damage point.
    let ordered = utils::send(
        &mut app,
        0,
        vec![
            utils::select(mortar),
            utils::set_stance(Stance::HoldFire),
            utils::attack(peasant, true),
        ],
    );
    let fired = utils::done_at(ordered, human::MORTAR_DAMAGE_POINT);
    utils::run_until(&mut app, fired);

    // Told to stop, it fires no second shell; player 1's grunt, six cells
    // off and out of its acquire range until sent, walks in and fells it, 10
    // to its 5, 23 ticks after its order lands (measured).
    utils::send(&mut app, 0, vec![utils::stop()]);
    let struck = utils::send(
        &mut app,
        1,
        vec![utils::select(grunt), utils::attack(mortar, true)],
    );
    let fell = struck + 23;
    let mortar_fell = (
        mortar,
        Some(0),
        DeathCause::Killed {
            by: grunt,
            by_owner: Some(1),
        },
    );
    utils::pin!(
        app,
        fell,
        announced::died(&app),
        vec![] => vec![mortar_fell]
    );

    // The shell lands after the mortar fell, felling the peasant: the kill
    // is still player 0's, and so is the whole 14 of the shell's direct hit.
    utils::pin!(
        app,
        fired + SHELL_FLIGHT_TICKS_OVER_6_CELLS,
        (
            announced::died(&app),
            utils::killed(&app, 0, "peasant"),
            utils::lost(&app, 1, "peasant"),
            utils::damage_dealt(&app, 0)
        ),
        (vec![mortar_fell], 0, 0, FixedU64::ZERO)
            => (
                vec![
                    mortar_fell,
                    (
                        peasant,
                        Some(1),
                        DeathCause::Killed {
                            by: mortar,
                            by_owner: Some(0),
                        },
                    ),
                ],
                1,
                1,
                FixedU64::from_num(14)
            )
    );
}

#[test]
fn passengers_lost_with_killed_transport_count_for_both_sides() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement_with_health(&mut map, "pig_farm", 10, 10, 0, 10);
    utils::add_placement(&mut map, "peon", 12, 10, 0);
    utils::add_placement(&mut map, "grunt", 9, 10, 1);
    let mut app = utils::game(map, &[]);
    announced::record(&mut app);
    let farm = utils::entity(&app, 0, "pig_farm");
    let peon = utils::entity(&app, 0, "peon");
    let grunt = utils::entity(&app, 1, "grunt");

    // The peon crawls into the farm beside it, going off the map.
    let boarded = utils::send(
        &mut app,
        0,
        vec![utils::select(peon), utils::board(farm, true)],
    );
    utils::pin!(
        app,
        boarded,
        (utils::passengers(&app, farm), announced::hidden(&app)),
        (vec![], vec![])
            => (vec![peon], vec![(peon, CellPos::new(12, 10).middle())])
    );

    // Player 1's grunt fells the farm, 10 to its 10, and the peon inside
    // burns with it: both are player 0's losses and player 1's kills.
    let landed = utils::send(
        &mut app,
        1,
        vec![utils::select(grunt), utils::attack(farm, true)],
    );
    utils::pin!(
        app,
        utils::done_at(landed, orc::GRUNT_DAMAGE_POINT),
        (
            utils::lost(&app, 0, "pig_farm"),
            utils::lost(&app, 0, "peon"),
            utils::killed(&app, 1, "pig_farm"),
            utils::killed(&app, 1, "peon")
        ),
        (0, 0, 0, 0) => (1, 1, 1, 1)
    );
}

//
// ─── Damage ───────────────────────────────────────────────────────────────────
//

#[test]
fn weapon_damage_counts_in_full_past_remaining_health() {
    let mut app = grunt_and_wounded_peasant(1);
    let grunt = utils::entity(&app, 1, "grunt");
    let peasant = utils::entity(&app, 0, "peasant");

    // The grunt's blow fells the unarmored peasant: it counts for its dealer
    // and its taker whole, all 10 of it, though the peasant had only 5 to
    // lose.
    let landed = utils::send(
        &mut app,
        1,
        vec![utils::select(grunt), utils::attack(peasant, true)],
    );
    utils::pin!(
        app,
        utils::done_at(landed, orc::GRUNT_DAMAGE_POINT),
        (utils::damage_dealt(&app, 1), utils::damage_taken(&app, 0)),
        (FixedU64::ZERO, FixedU64::ZERO) => (FixedU64::from_num(10), FixedU64::from_num(10))
    );
    assert_eq!(
        (utils::damage_dealt(&app, 0), utils::damage_taken(&app, 1)),
        (FixedU64::ZERO, FixedU64::ZERO)
    );
}

//
// ─── Economy ──────────────────────────────────────────────────────────────────
//

#[test]
fn starting_stockpile_is_not_gathering() {
    let mut app = town_hall(&[(0, "gold", 500)]);
    announced::record(&mut app);

    // The scenario's grant is not something a carrier banked.
    utils::run_until(&mut app, 1);
    assert_eq!(
        (
            utils::stock(&app, 0, "gold"),
            utils::gathered(&app, 0, "gold"),
            announced::gathered(&app)
        ),
        (500, 0, vec![])
    );
}

#[test]
fn banked_load_counts_toward_gathering() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "town_hall", 10, 10, 0);
    utils::add_neutral(&mut map, "gold_mine", 14, 10, 5);
    utils::add_placement(&mut map, "peasant", 13, 12, 0);
    let mut app = utils::game(map, &[]);
    announced::record(&mut app);
    let hall = utils::entity(&app, 0, "town_hall");
    let peasant = utils::entity(&app, 0, "peasant");
    let mine = utils::neutral(&app, "gold_mine");

    // Standing beside both the mine and the hall, the peasant mines the
    // mine's last five gold from the tick its order lands and banks them the
    // tick after it is done, announced at the hall: what it banked is what
    // was gathered.
    let sent = utils::send(
        &mut app,
        0,
        vec![utils::select(peasant), utils::send_to(mine, true)],
    );
    utils::pin!(
        app,
        utils::done_at(sent, shared::WORKER_GATHER_TICKS) + 1,
        (
            utils::stock(&app, 0, "gold"),
            utils::gathered(&app, 0, "gold"),
            announced::gathered(&app)
        ),
        (0, 0, vec![]) => (5, 5, vec![(0, "gold".to_string(), 5, hall)])
    );
}

#[test]
fn canceled_site_refunds_its_charge_naming_same_reason() {
    let mut app = peasant_beside_site();
    let peasant = utils::entity(&app, 0, "peasant");

    // Founding the site charges the farm's price, for its construction.
    let founded = utils::send(
        &mut app,
        0,
        vec![utils::build(peasant, "farm", 10, 10, true)],
    );
    utils::pin!(
        app,
        founded,
        utils::spent_each(&app, 0, utils::GOLD_AND_WOOD),
        [0, 0] => [40, 20]
    );
    let site = utils::entity(&app, 0, "farm");
    assert_eq!(
        announced::charged(&app),
        vec![(
            0,
            price::from([("gold", 40), ("wood", 20)]),
            SpendCause::Construction { site }
        )]
    );

    // Canceling gives the whole charge back, naming exactly the reason it was
    // charged for, so the two net out; the charge itself is not rewritten.
    let canceled = utils::send(&mut app, 0, vec![utils::cancel_build(site)]);
    utils::pin!(
        app,
        canceled,
        utils::refunded_each(&app, 0, utils::GOLD_AND_WOOD),
        [0, 0] => [40, 20]
    );
    assert_eq!(announced::refunded(&app), announced::charged(&app));
    assert_eq!(utils::spent_each(&app, 0, utils::GOLD_AND_WOOD), [40, 20]);
}

#[test]
fn canceled_training_refunds_its_charge_naming_same_reason() {
    let mut app = town_hall(&[(0, "gold", 500)]);
    let hall = utils::entity(&app, 0, "town_hall");

    // Queuing a peasant charges its 50 gold, for training at the hall.
    let queued = utils::send(&mut app, 0, vec![utils::train(hall, "peasant")]);
    utils::pin!(app, queued, utils::spent(&app, 0, "gold"), 0 => 50);
    assert_eq!(
        announced::charged(&app),
        vec![(
            0,
            price::from([("gold", 50)]),
            SpendCause::Training { trainer: hall }
        )]
    );

    // Canceling it gives the whole charge back, naming exactly the reason it
    // was charged for; the charge itself is not rewritten.
    let canceled = utils::send(&mut app, 0, vec![utils::cancel_train(hall, 0)]);
    utils::pin!(app, canceled, utils::refunded(&app, 0, "gold"), 0 => 50);
    assert_eq!(announced::refunded(&app), announced::charged(&app));
    assert_eq!(utils::spent(&app, 0, "gold"), 50);
}

#[test]
fn canceled_research_refunds_its_charge_naming_same_reason() {
    let mut app = smithy();
    let blacksmith = utils::entity(&app, 0, "blacksmith");
    let iron_weapons = utils::research_id(&app, "iron_weapons");

    // Starting iron weapons charges its 100 gold and 50 wood.
    let started = utils::send(&mut app, 0, vec![utils::research(blacksmith, iron_weapons)]);
    utils::pin!(
        app,
        started,
        utils::spent_each(&app, 0, utils::GOLD_AND_WOOD),
        [0, 0] => [100, 50]
    );
    assert_eq!(
        announced::charged(&app),
        vec![(
            0,
            price::from([("gold", 100), ("wood", 50)]),
            SpendCause::Research {
                research: iron_weapons
            }
        )]
    );

    // Canceling it gives the whole charge back, naming exactly the reason it
    // was charged for; the charge itself is not rewritten.
    let canceled = utils::send(
        &mut app,
        0,
        vec![utils::cancel_research(blacksmith, iron_weapons)],
    );
    utils::pin!(
        app,
        canceled,
        utils::refunded_each(&app, 0, utils::GOLD_AND_WOOD),
        [0, 0] => [100, 50]
    );
    assert_eq!(announced::refunded(&app), announced::charged(&app));
    assert_eq!(utils::spent_each(&app, 0, utils::GOLD_AND_WOOD), [100, 50]);
}

#[test]
fn repair_charges_name_their_target() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement_with_health(&mut map, "farm", 10, 10, 0, 100);
    utils::add_placement(&mut map, "peasant", 9, 10, 0);
    let mut app = utils::game(map, &[(0, "gold", 100), (0, "wood", 100)]);
    announced::record(&mut app);
    let farm = utils::entity(&app, 0, "farm");
    let peasant = utils::entity(&app, 0, "peasant");

    // The peasant mends the farm by its rise, its 200 health over its rise,
    // from the tick its order lands, and bills a quarter of the farm's 40
    // gold and 20 wood for a full restore a whole unit at a time as it
    // accrues: the first gold, for the first 20 health, on the seventh tick
    // of work, six leaving the farm a hair short of them in fixed point.
    let landed = utils::send(
        &mut app,
        0,
        vec![utils::select(peasant), utils::repair(farm, true)],
    );
    utils::pin!(
        app,
        utils::done_at(landed, 7),
        (utils::spent(&app, 0, "gold"), announced::charged(&app)),
        (0, vec![])
            => (1, vec![(0, price::from([("gold", 1)]), SpendCause::Repair { target: farm })])
    );

    // The fourth and last charge falls due on the 25th tick of work: the
    // farm is billed 4 gold and 2 wood over four charges (measured), every
    // one naming it. A gold falls due every 20 health and a wood every 40,
    // so every second charge bills both. The fifth gold, due with the last of
    // the 100 health, falls a hair short in fixed point, and a job that ends
    // owing less than a whole unit is never billed it.
    utils::pin!(
        app,
        utils::done_at(landed, 25),
        utils::spent_each(&app, 0, utils::GOLD_AND_WOOD),
        [3, 1] => [4, 2]
    );

    // Full on the 31st tick of work, a hair short of it the tick before in
    // fixed point (measured), the job bills nothing more.
    utils::pin!(
        app,
        utils::done_at(landed, 31),
        utils::pool(&app, farm, PoolId::HEALTH),
        FixedU64::lit("199.9999999977") => FixedU64::from_num(200)
    );
    assert_eq!(utils::spent_each(&app, 0, utils::GOLD_AND_WOOD), [4, 2]);
    let gold = price::from([("gold", 1)]);
    let gold_and_wood = price::from([("gold", 1), ("wood", 1)]);
    let repair = SpendCause::Repair { target: farm };
    assert_eq!(
        announced::charged(&app),
        vec![
            (0, gold.clone(), repair),
            (0, gold_and_wood.clone(), repair),
            (0, gold, repair),
            (0, gold_and_wood, repair)
        ]
    );
}

#[test]
fn completed_research_counts_toward_researches_and_its_price_toward_spending() {
    let mut app = smithy();
    let blacksmith = utils::entity(&app, 0, "blacksmith");
    let iron_weapons = utils::research_id(&app, "iron_weapons");

    // The whole price is spent the tick the order lands, and the research
    // counts the tick it completes.
    let landed = utils::send(&mut app, 0, vec![utils::research(blacksmith, iron_weapons)]);
    utils::pin!(
        app,
        landed,
        utils::spent_each(&app, 0, utils::GOLD_AND_WOOD),
        [0, 0] => [100, 50]
    );
    utils::pin!(
        app,
        utils::done_at(landed, human::IRON_WEAPONS_TICKS),
        utils::researches_completed(&app, 0),
        0 => 1
    );
}

//
// ─── Skill casts ──────────────────────────────────────────────────────────────
//

#[test]
fn skill_cast_names_entity_it_was_applied_to_and_charges_nothing() {
    let mut app = shaman_and_enemy_grunt();
    let shaman = utils::entity(&app, 0, "shaman");
    let withering = utils::skill_id(&app, "withering");
    let grunt = utils::entity(&app, 1, "grunt");

    // The curse lands the tick it is cast: the cast names the shaman and the
    // grunt it landed on, and paying only energy, it is no charge.
    let cast = utils::send(
        &mut app,
        0,
        vec![utils::use_skill_on(
            shaman,
            withering,
            SkillTarget::Entity(grunt),
        )],
    );
    utils::pin!(
        app,
        cast,
        (utils::skills_cast(&app, 0), announced::cast(&app)),
        (0, vec![])
            => (1, vec![utils::skill_cast_event(shaman, SkillTarget::Entity(grunt), withering)])
    );
    assert_eq!(announced::charged(&app), vec![]);
}

#[test]
fn cast_on_ground_names_cell_it_landed_on() {
    let mut app = shaman_and_enemy_grunt();
    let shaman = utils::entity(&app, 0, "shaman");
    let fog_cloud = utils::skill_id(&app, "fog_cloud");

    // A cast on the ground names the cell, not the caster standing elsewhere.
    let cast = utils::send(
        &mut app,
        0,
        vec![utils::use_skill_on(
            shaman,
            fog_cloud,
            SkillTarget::Cell(CellPos::new(9, 9)),
        )],
    );
    utils::pin!(
        app,
        cast,
        announced::cast(&app),
        vec![]
            => vec![utils::skill_cast_event(
                shaman,
                SkillTarget::Cell(CellPos::new(9, 9)),
                fog_cloud
            )]
    );
}

#[test]
fn cast_paid_at_start_is_announced_when_it_lands_not_when_it_pays() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement_with_pools(
        &mut map,
        "arbiter",
        5,
        5,
        0,
        &[("energy", PoolInitial::Full)],
    );
    utils::add_placement(&mut map, "grunt", 10, 5, 1);
    let mut app = utils::game(map, &[]);
    announced::record(&mut app);
    let arbiter = utils::entity(&app, 0, "arbiter");
    let drag_in = utils::skill_id(&app, "drag_in");

    // Drag in pays its 100 energy on the tick the cast starts, and is
    // announced only on its point, as it lands, once.
    let cast = utils::send(
        &mut app,
        0,
        vec![utils::use_skill_on(
            arbiter,
            drag_in,
            SkillTarget::Cell(CellPos::new(10, 5)),
        )],
    );
    utils::pin!(
        app,
        cast,
        (utils::pool(&app, arbiter, PoolId::ENERGY), announced::cast(&app)),
        (FixedU64::from_num(200), vec![]) => (FixedU64::lit("100.5"), vec![])
    );
    let landed = utils::done_at(cast, conclave::DRAG_IN_POINT_TICKS);
    utils::pin!(
        app,
        landed,
        (utils::skills_cast(&app, 0), announced::cast(&app)),
        (0, vec![])
            => (
                1,
                vec![utils::skill_cast_event(
                    arbiter,
                    SkillTarget::Cell(CellPos::new(10, 5)),
                    drag_in
                )]
            )
    );
    utils::run_until(&mut app, landed + 1);
    assert_eq!(announced::cast(&app).len(), 1);
}

#[test]
fn player_skill_cast_counts_toward_skills_cast() {
    let mut app = town_hall(&[(0, "gold", 50)]);
    let war_drums = utils::skill_id(&app, "war_drums");

    // A player's own skill is a skill cast, not only an entity's; its gold is
    // spent with it.
    let cast = utils::send(&mut app, 0, vec![utils::use_player_skill(war_drums)]);
    utils::pin!(
        app,
        cast,
        (utils::skills_cast(&app, 0), utils::spent(&app, 0, "gold")),
        (0, 0) => (1, 50)
    );
}

#[test]
fn raise_counts_as_cast_not_production() {
    let mut app = necromancer_and_body();
    let necromancer = utils::entity(&app, 0, "necromancer");
    let raise_dead = utils::skill_id(&app, "raise_dead");
    let [(body, _)] = announced::bequeathed(&app)[..] else {
        unreachable!("the felled peasant left one body")
    };

    // The raise goes off on its point, spends the body and sets down two
    // skeletons; neither is production, its energy is no resource charge, and
    // spending the body is no second loss.
    let cast = utils::send(
        &mut app,
        0,
        vec![utils::use_skill_on(
            necromancer,
            raise_dead,
            SkillTarget::Entity(body),
        )],
    );
    utils::pin!(
        app,
        utils::done_at(cast, undead::RAISE_DEAD_POINT_TICKS),
        (
            utils::skills_cast(&app, 0),
            announced::spent(&app).len(),
            announced::raised(&app).len()
        ),
        (0, 0, 0) => (1, 1, 2)
    );
    assert_eq!(
        (
            utils::produced(&app, 0, "skeleton"),
            utils::spent_each(&app, 0, utils::GOLD_AND_WOOD),
            utils::lost(&app, 0, "peasant"),
            utils::killed(&app, 0, "peasant")
        ),
        (0, [0, 0], 1, 0)
    );
}

#[test]
fn rising_summon_counts_as_cast_not_production() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "warren", 5, 5, 0);
    let mut app = utils::game(map, &[(0, "gold", 400), (0, "wood", 400)]);
    announced::record(&mut app);
    let warren = utils::entity(&app, 0, "warren");
    let raise_burrow = utils::skill_id(&app, "raise_burrow");

    // The raise goes off on its point and sets down a rising burrow.
    let cast = utils::send(
        &mut app,
        0,
        vec![utils::use_skill_on(
            warren,
            raise_burrow,
            SkillTarget::Cell(CellPos::new(12, 5)),
        )],
    );
    let landed = utils::done_at(cast, swarm::RAISE_BURROW_POINT_TICKS);
    utils::pin!(
        app,
        landed,
        (
            utils::skills_cast(&app, 0),
            announced::summoned(&app).len()
        ),
        (0, 0) => (1, 1)
    );
    let burrow = utils::entity(&app, 0, "burrow");

    // It rises, and is still no production: a built site counts once it has
    // risen, a summoned one never.
    utils::pin!(
        app,
        utils::done_at(landed, swarm::BURROW_RISE_TICKS),
        announced::risen(&app),
        vec![] => vec![(burrow, Some(0), warren)]
    );
    assert_eq!(utils::produced(&app, 0, "burrow"), 0);
}

//
// ─── Off the map, and what is left behind ─────────────────────────────────────
//

#[test]
fn remains_name_entity_they_are_left_by() {
    let mut app = grunt_and_wounded_peasant(1);
    let grunt = utils::entity(&app, 1, "grunt");
    let peasant = utils::entity(&app, 0, "peasant");

    // The peasant falls on the grunt's first blow and lies dying; the tick
    // after its dying phase its body appears, announced naming the peasant it
    // was left by, so a cue can be drawn without looking either up.
    let landed = utils::send(
        &mut app,
        1,
        vec![utils::select(grunt), utils::attack(peasant, true)],
    );
    let fell = utils::done_at(landed, orc::GRUNT_DAMAGE_POINT);
    utils::pin!(
        app,
        utils::done_at(fell + 1, shared::FALLS_DYING_TICKS) + 1,
        bequeathers(&app),
        vec![] => vec![peasant]
    );
}

#[test]
fn raise_announces_body_it_spent() {
    let mut app = necromancer_and_body();
    let necromancer = utils::entity(&app, 0, "necromancer");
    let raise_dead = utils::skill_id(&app, "raise_dead");
    let [(body, _)] = announced::bequeathed(&app)[..] else {
        unreachable!("the felled peasant left one body")
    };

    // On the tick it lands, the raise announces the body it spent, where it
    // lay, and each skeleton it sets down remembers the body it came out of.
    let cast = utils::send(
        &mut app,
        0,
        vec![utils::use_skill_on(
            necromancer,
            raise_dead,
            SkillTarget::Entity(body),
        )],
    );
    utils::pin!(
        app,
        utils::done_at(cast, undead::RAISE_DEAD_POINT_TICKS),
        (
            announced::spent(&app),
            announced::raised(&app)
                .into_iter()
                .map(|(_, _, _, from)| from)
                .collect::<Vec<_>>()
        ),
        (vec![], vec![])
            => (
                vec![(body, CellPos::new(8, 5).middle(), necromancer)],
                vec![body, body]
            )
    );
}

#[test]
fn boarding_and_unloading_announce_going_off_map_and_back() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "bunker", 10, 10, 0);
    utils::add_placement(&mut map, "archer", 12, 10, 0);
    let mut app = utils::game(map, &[]);
    announced::record(&mut app);
    let bunker = utils::entity(&app, 0, "bunker");
    let archer = utils::entity(&app, 0, "archer");

    // In the bunker's load range already, the archer steps in from where it
    // stood, and the announcement says it went off the map, and where from.
    let boarded = utils::send(
        &mut app,
        0,
        vec![utils::select(archer), utils::board(bunker, true)],
    );
    utils::pin!(
        app,
        boarded,
        announced::hidden(&app),
        vec![] => vec![(archer, CellPos::new(12, 10).middle())]
    );

    // Unloading puts it back beside the bunker, on the first free cell of the
    // ring around it, (10, 9), and says that and where too.
    let unloaded = utils::send(
        &mut app,
        0,
        vec![utils::select(bunker), utils::unload(bunker, true)],
    );
    utils::pin!(
        app,
        unloaded,
        announced::revealed(&app),
        vec![] => vec![(archer, CellPos::new(10, 9).middle())]
    );
}

//
// ─── Helpers ──────────────────────────────────────────────────────────────────
//

/// Ticks a mortar's shell takes over the 6 cells to its aim: 6 ÷ 0.2 a tick,
/// the speed held a hair under 0.2 in fixed point, so a hair over 30 ticks,
/// rounded up to 31.
const SHELL_FLIGHT_TICKS_OVER_6_CELLS: u32 = 31;

/// A game on a 32×32 field with player 0's town hall at (10, 10) and nothing
/// else, starting with `stockpile`, announcements recorded from the start.
fn town_hall(stockpile: &[(PlayerId, &str, u32)]) -> App {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "town_hall", 10, 10, 0);
    let mut app = utils::game(map, stockpile);
    announced::record(&mut app);
    app
}

/// A game on a 32×32 field with player 0's peasant at (9, 10), beside where a
/// farm anchored at (10, 10) would stand, and the 40 gold and 20 wood one
/// costs, announcements recorded from the start.
fn peasant_beside_site() -> App {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "peasant", 9, 10, 0);
    let mut app = utils::game(map, &[(0, "gold", 40), (0, "wood", 20)]);
    announced::record(&mut app);
    app
}

/// A game on a 32×32 field with `grunt_owner`'s grunt at (8, 4) and player
/// 0's peasant beside it at (8, 5), wounded to 5 health so the grunt's first
/// blow fells it, announcements recorded from the start.
fn grunt_and_wounded_peasant(grunt_owner: PlayerId) -> App {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "grunt", 8, 4, grunt_owner);
    utils::add_placement_with_health(&mut map, "peasant", 8, 5, 0, 5);
    let mut app = utils::game(map, &[]);
    announced::record(&mut app);
    app
}

/// A game on a 32×32 field with player 0's shaman at (5, 5), its energy full,
/// and player 1's grunt three cells off at (8, 5), announcements recorded from
/// the start.
fn shaman_and_enemy_grunt() -> App {
    let mut map = utils::field_map(32, 32);
    utils::add_placement_with_pools(
        &mut map,
        "shaman",
        5,
        5,
        0,
        &[("energy", PoolInitial::Full)],
    );
    utils::add_placement(&mut map, "grunt", 8, 5, 1);
    let mut app = utils::game(map, &[]);
    announced::record(&mut app);
    app
}

/// A game on a 32×32 field with player 0's necromancer at (5, 5), its energy
/// full, announcements recorded from the start, and the body of its own
/// peasant at (8, 5), felled there by its own grunt at (8, 4): the peasant, 5
/// health, falls on the grunt's first blow, a loss that earns player 0 no
/// kill, lies dying, and its body appears the tick after; the session is run
/// to that tick.
fn necromancer_and_body() -> App {
    let mut map = utils::field_map(32, 32);
    utils::add_placement_with_pools(
        &mut map,
        "necromancer",
        5,
        5,
        0,
        &[("energy", PoolInitial::Full)],
    );
    utils::add_placement(&mut map, "grunt", 8, 4, 0);
    utils::add_placement_with_health(&mut map, "peasant", 8, 5, 0, 5);
    let mut app = utils::game(map, &[]);
    announced::record(&mut app);
    let grunt = utils::entity(&app, 0, "grunt");
    let peasant = utils::entity(&app, 0, "peasant");
    let attacked = utils::send(
        &mut app,
        0,
        vec![utils::select(grunt), utils::attack(peasant, true)],
    );
    let fell = utils::done_at(attacked, orc::GRUNT_DAMAGE_POINT);
    utils::pin!(
        app,
        fell,
        (announced::died(&app), utils::lost(&app, 0, "peasant")),
        (vec![], 0)
            => (
                vec![(
                    peasant,
                    Some(0),
                    DeathCause::Killed {
                        by: grunt,
                        by_owner: Some(0),
                    },
                )],
                1
            )
    );
    assert_eq!(utils::killed(&app, 0, "peasant"), 0);
    utils::pin!(
        app,
        utils::done_at(fell + 1, shared::FALLS_DYING_TICKS) + 1,
        bequeathers(&app),
        vec![] => vec![peasant]
    );
    app
}

/// The bodies announced as remains so far, as the entity each was left by,
/// in order.
fn bequeathers(app: &App) -> Vec<SimulationId> {
    announced::bequeathed(app)
        .into_iter()
        .map(|(_, of)| of)
        .collect()
}

/// A game on a 32×32 field with player 0's blacksmith at (10, 10), 100 gold
/// and 50 wood, iron weapons' price, and announcements recorded from the start.
fn smithy() -> App {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "blacksmith", 10, 10, 0);
    let mut app = utils::game(map, &[(0, "gold", 100), (0, "wood", 50)]);
    announced::record(&mut app);
    app
}
