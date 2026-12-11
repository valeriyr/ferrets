//! Statistics: what each player's tally counts, and what each tick announces.

mod utils;

use bevy::prelude::{App, FixedLast, IntoScheduleConfigs, Res, ResMut, Resource};

use ferrets_bevy::{
    GameSet,
    content::pool::PoolInitial,
    geometry::cell_pos::CellPos,
    math::FixedU64,
    simulation::{
        command::SkillTarget,
        events::{EventRecord, SimulationEvent, SpawnCause},
    },
};

use utils::{orc, shared, swarm, undead};

//
// ─── Production ───────────────────────────────────────────────────────────────
//

#[test]
fn raise_counts_as_cast_not_production() {
    let mut app = necromancer_and_body();
    let necromancer = utils::entity(&app, 0, "necromancer");
    let raise_dead = utils::skill_id(&app, "raise_dead");
    let [body] = utils::remains(&app)[..] else {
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
            utils::remains(&app).len(),
            utils::entities(&app, 0, "skeleton").len()
        ),
        (0, 1, 0) => (1, 0, 2)
    );
    assert_eq!(
        (
            utils::produced(&app, 0, "skeleton"),
            utils::spent(&app, 0, "gold"),
            utils::spent(&app, 0, "wood"),
            utils::lost(&app, 0, "peasant"),
            utils::killed(&app, 0, "peasant")
        ),
        (0, 0, 0, 1, 0)
    );
}

#[test]
fn rising_summon_counts_as_cast_not_production() {
    let mut map = utils::field_map(32, 32);
    utils::add_placement(&mut map, "warren", 5, 5, 0);
    let mut app = utils::game(map, &[(0, "gold", 400), (0, "wood", 400)]);
    let warren = utils::entity(&app, 0, "warren");
    let raise_burrow = utils::skill_id(&app, "raise_burrow");

    // The raise goes off on its landing tick and sets down a rising burrow.
    let cast = utils::send(
        &mut app,
        0,
        vec![utils::use_skill_on(
            warren,
            raise_burrow,
            SkillTarget::Cell(CellPos::new(12, 5)),
        )],
    );
    utils::pin!(
        app,
        cast,
        (
            utils::skills_cast(&app, 0),
            utils::entities(&app, 0, "burrow").len()
        ),
        (0, 0) => (1, 1)
    );
    let burrow = utils::entity(&app, 0, "burrow");

    // It rises, and is still no production: a built site counts once it has
    // risen, a summoned one never.
    utils::pin!(
        app,
        utils::done_at(cast, swarm::BURROW_RISE_TICKS),
        utils::rising(&app, burrow),
        true => false
    );
    assert_eq!(utils::produced(&app, 0, "burrow"), 0);
}

//
// ─── What the tick announces ──────────────────────────────────────────────────
//

#[test]
fn raise_announces_body_it_spent() {
    let mut app = necromancer_and_body();
    let necromancer = utils::entity(&app, 0, "necromancer");
    let raise_dead = utils::skill_id(&app, "raise_dead");
    let [body] = utils::remains(&app)[..] else {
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
    let spent = |app: &App| {
        announced(app).iter().any(|event| match event {
            SimulationEvent::RemainsSpent {
                remains, position, ..
            } => *remains == body && *position == CellPos::new(8, 5).middle(),
            _ => false,
        })
    };
    let raised_from_body = |app: &App| {
        announced(app)
            .iter()
            .filter(|event| match event {
                SimulationEvent::EntitySpawned {
                    cause: SpawnCause::Raised { from, .. },
                    ..
                } => *from == body,
                _ => false,
            })
            .count()
    };
    utils::pin!(
        app,
        utils::done_at(cast, undead::RAISE_DEAD_POINT_TICKS),
        (spent(&app), raised_from_body(&app)),
        (false, 0) => (true, 2)
    );
}

//
// ─── Helpers ──────────────────────────────────────────────────────────────────
//

/// A game on a 32×32 field with player 0's necromancer at (5, 5), its energy
/// full, announcements recorded from the start, and the body of its own
/// peasant at (8, 5), felled there by its own
/// grunt at (8, 4): the peasant, 5 health, falls on the grunt's first blow, a
/// loss player 0 is not credited a kill for, lies dying, and its body appears
/// the tick after; the session is run to that tick.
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
    utils::add_placement_with_pools(
        &mut map,
        "peasant",
        8,
        5,
        0,
        &[("health", PoolInitial::Amount(FixedU64::from_num(5)))],
    );
    let mut app = utils::game(map, &[]);
    record_announcements(&mut app);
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
        (utils::alive(&app, peasant), utils::lost(&app, 0, "peasant")),
        (true, 0) => (false, 1)
    );
    assert_eq!(utils::killed(&app, 0, "peasant"), 0);
    utils::pin!(
        app,
        utils::done_at(fell + 1, shared::FALLS_DYING_TICKS) + 1,
        utils::remains(&app).len(),
        0 => 1
    );
    app
}

/// The announcements [`record_announcements`] keeps.
#[derive(Resource)]
struct Announced(Vec<SimulationEvent>);

/// Keeps every tick's announcements, read back by [`announced`]: a game's
/// system in [`GameSet`] reads the tick's record before the tick retires it.
fn record_announcements(app: &mut App) {
    app.insert_resource(Announced(Vec::new()));
    app.add_systems(FixedLast, note_announced.in_set(GameSet));
}

/// Adds the tick's announcements to [`Announced`].
fn note_announced(record: Res<EventRecord>, mut seen: ResMut<Announced>) {
    seen.0.extend(record.events().iter().cloned());
}

/// Every announcement made since [`record_announcements`], in order.
fn announced(app: &App) -> Vec<SimulationEvent> {
    app.world().resource::<Announced>().0.clone()
}
