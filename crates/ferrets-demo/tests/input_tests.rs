//! What the demo does with a pointer on the map.

mod utils;

use std::assert_matches;

use bevy::{
    ecs::system::RunSystemOnce, picking::hover::Hovered, prelude::*, state::app::StatesPlugin,
    ui::Pressed,
};

use ferrets_bevy::{
    content::{
        coverage::Coverage,
        field::FieldPlacement,
        location::Solidity,
        movement::MovementDef,
        registry::ContentRegistry,
        relation::{Relation, Relations},
        skills::{EntityCastEffect, SkillCaster, SummonArrival},
    },
    geometry::{
        cell_pos::CellPos, cell_rect::CellRect, cell_size::CellSize, projection::Projection,
    },
    input::PendingInput,
    recording::playback,
    replay::{
        buffer::SharedBuffer,
        header::{RecordedGame, ReplayHeader},
        recorder::Recorder,
        replay::Replay,
    },
    simulation::{
        command::{PlayerCommand, SelectMode},
        components::{
            attached::AttachedComponent,
            entity_info::EntityInfoComponent,
            location::LocationComponent,
            morph::MorphComponent,
            owner::OwnerComponent,
            rally::{RallyPointComponent, RallyTarget},
            rise::RisingComponent,
            stance::Stance,
            warp::WarpComponent,
        },
        fields::{self, FieldGrid},
        grid_mark::Plane,
        ground::{Parting, Posture},
        map::Map,
        movement_model::MovementModel,
        resources::PlayerResources,
        selection::Selection,
        session::{GameResult, GameSession, Winner, local_role::LocalRole},
        simulation_id::SimulationId,
        visibility::{Sighting, VisibilityGrid},
    },
};
use ferrets_demo::{
    input,
    render::{Holds, MadeOutFootprint, Sighted},
    states::GameState,
};

//
// ─── Placement ghost ──────────────────────────────────────────────────────────
//

#[test]
fn ghost_refuses_ground_held_by_what_side_makes_out_and_reveals_nothing_else() {
    let mut app = utils::demo_map_app(MovementModel::Continuous);
    // A rival's burrowed swarmling at (22, 22) claims no cell but holds its
    // ground, which no building is raised over. A rival's barracks at
    // (25, 25) claims its cells.
    let (swarmling, _) = utils::create_entity(
        app.world_mut(),
        "swarmling_burrowed",
        utils::cell(22, 22),
        Some(1),
    )
    .expect("the demo content defines a burrowed swarmling");
    let (barracks, _) =
        utils::create_entity(app.world_mut(), "barracks", utils::cell(25, 25), Some(1))
            .expect("the demo content defines a barracks");

    // A barracks anchored at (20, 20) reaches (22, 22).
    assert!(
        !fits(
            &app,
            "barracks",
            CellPos::new(20, 20),
            &[swarmling, barracks]
        ),
        "a building is refused over ground the side makes out as held"
    );
    assert!(
        fits(&app, "barracks", CellPos::new(20, 20), &[barracks]),
        "the ghost reveals no burrowed enemy the side does not make out"
    );
    assert!(
        fits(
            &app,
            "swarmling",
            CellPos::new(22, 22),
            &[swarmling, barracks]
        ),
        "a mover stands over what is underfoot"
    );
    assert!(
        !fits(
            &app,
            "barracks",
            CellPos::new(25, 25),
            &[swarmling, barracks]
        ),
        "the ghost refuses what claims its cells"
    );
}

#[test]
fn ghost_refuses_ground_reserved_for_change_side_makes_out() {
    // A gryphon aloft on (30..=31, 30..=31) lands as a gryphon on the ground,
    // reserving the same 2×2 there for the twenty ticks it takes. A farm, and
    // a corpse claiming no cells, are refused on the reserved ground while
    // the side makes the gryphon out, and fit where it does not.
    let mut app = utils::demo_map_app(MovementModel::Continuous);
    let (gryphon, gryphon_id) = utils::create_entity(
        app.world_mut(),
        "gryphon_aloft",
        utils::cell(30, 30),
        Some(0),
    )
    .expect("the demo content defines a gryphon aloft");
    utils::select(&mut app, gryphon_id, SelectMode::Replace);
    utils::push_command(
        &mut app,
        PlayerCommand::Morph {
            type_name: "gryphon".to_string(),
            flush: true,
        },
    );
    utils::run_ticks(&mut app, utils::APPLY + 2);
    assert!(
        app.world()
            .get::<MorphComponent>(gryphon)
            .and_then(MorphComponent::as_under_way)
            .is_some_and(|under_way| under_way.reservation.is_some()),
        "the landing reserves its ground"
    );

    for name in ["farm", "corpse"] {
        assert!(
            !fits(&app, name, CellPos::new(30, 30), &[gryphon]),
            "{name}"
        );
        assert!(fits(&app, name, CellPos::new(30, 30), &[]), "{name}");
    }
}

#[test]
fn ghost_measures_reserved_ground_off_lattice_by_its_circle() {
    // A gryphon aloft moved to (31.3, 31) lands there, reserving the 2×2 from
    // round(30.3) = 30 and round(30) = 30, its circle of radius 1 reaching
    // 32.3, into column 32. The ghost makes out the reservation by those
    // cells and the cells its circle lies over, and a grunt arriving fixed is
    // refused on the overhang at (32, 31), and fits a column further.
    let mut app = utils::demo_map_app(MovementModel::Continuous);
    let (gryphon, gryphon_id) = utils::create_entity(
        app.world_mut(),
        "gryphon_aloft",
        utils::cell(30, 30),
        Some(0),
    )
    .expect("the demo content defines a gryphon aloft");
    utils::select(&mut app, gryphon_id, SelectMode::Replace);
    utils::push_command(
        &mut app,
        PlayerCommand::Move {
            target: utils::point("31.3", "31"),
            flush: true,
        },
    );
    utils::run_ticks(&mut app, utils::APPLY + 4);
    assert_eq!(
        utils::position_of(app.world_mut(), gryphon),
        utils::point("31.3", "31")
    );
    utils::push_command(
        &mut app,
        PlayerCommand::Morph {
            type_name: "gryphon".to_string(),
            flush: true,
        },
    );
    utils::run_ticks(&mut app, utils::APPLY + 2);

    let world = app.world();
    let seen = Sighted(Sighting::Seen);
    let footprints = input::made_out_footprints(
        world.resource::<ContentRegistry>(),
        world.resource::<Map>(),
        &input::Yielders::default(),
        std::iter::once((
            world
                .get::<EntityInfoComponent>(gryphon)
                .expect("a placed entity"),
            world
                .get::<LocationComponent>(gryphon)
                .expect("a placed entity"),
            &Visibility::Visible,
            Some(&seen),
            world.get::<AttachedComponent>(gryphon),
            world.get::<MorphComponent>(gryphon),
        )),
    );
    let reserved = footprints
        .iter()
        .find(|footprint| footprint.holds == Holds::Reserved)
        .expect("the landing reserves its ground");
    assert_eq!(
        reserved.rect,
        CellRect::new(CellPos::new(30, 30), CellSize::new(2, 2))
    );
    assert_eq!(
        reserved.bounds,
        CellRect::new(CellPos::new(30, 30), CellSize::new(3, 2))
    );
    assert!(!fits(&app, "grunt", CellPos::new(32, 31), &[gryphon]));
    assert!(fits(&app, "grunt", CellPos::new(33, 31), &[gryphon]));
}

#[test]
fn ghost_measures_body_by_its_shape_where_placement_does() {
    // A body claiming (25, 25) whose circle lies over (24, 25) as well. A
    // grunt on (24, 25), arriving fixed or at rest, is refused there by a
    // body contact would not part from it as the placement may — a fixed
    // one, an enemy, one it may not clear — and not by one that parts; so is a
    // 2×2 sieged tank on (23..=24, 24..=25), by the overhang alone. A farm on
    // the same cells, a footprint on the static plane, measures every body by
    // its shape.
    let app = utils::demo_map_app(MovementModel::Continuous);
    let registry = app.world().resource::<ContentRegistry>();
    let def = |name: &str| {
        registry
            .entity(name)
            .expect("the demo content defines the type")
    };
    let layers = def("grunt").location.expect("a grunt stands").occupies();
    let body = |parting| MadeOutFootprint {
        layers,
        rect: CellRect::new(CellPos::new(25, 25), CellSize::ONE),
        bounds: CellRect::new(CellPos::new(24, 25), CellSize::new(2, 1)),
        holds: Holds::Body {
            solidity: Solidity::Solid,
            plane: Plane::Claim,
            parting,
        },
    };
    let parting = body(Parting::Parts);
    let staying = body(Parting::Stays);
    let grunt_fits = |footprint, posture| {
        view_arriving(&app, &[footprint], posture, |view| {
            view.fits(def("grunt"), CellPos::new(24, 25))
        })
    };

    assert!(!grunt_fits(staying, Posture::Fixed));
    assert!(grunt_fits(parting, Posture::Fixed));
    assert!(!grunt_fits(staying, Posture::Resting));
    assert!(grunt_fits(parting, Posture::Resting));
    assert!(!view_arriving(&app, &[staying], Posture::Resting, |view| {
        view.fits(def("siege_tank"), CellPos::new(23, 24))
    }));
    assert!(!view_over(&app, &[parting], |view| view
        .fits(def("farm"), CellPos::new(23, 24))));
}

#[test]
fn ghost_measures_reserved_ground_by_its_shape_where_placement_does() {
    // Ground reserved on (25, 25) whose circle lies over (24, 25) as well. A
    // grunt arriving fixed on (24, 25) is refused there — the two fixed bodies
    // never part — and one arriving at rest is not, contact moving it off; a
    // 2×2 sieged tank on (23..=24, 24..=25), which never walks, arrives fixed
    // whatever the posture, refused there by the overhang alone.
    let app = utils::demo_map_app(MovementModel::Continuous);
    let registry = app.world().resource::<ContentRegistry>();
    let grunt = registry
        .entity("grunt")
        .expect("the demo content defines the type");
    let reserved = MadeOutFootprint {
        layers: grunt.location.expect("a grunt stands").occupies(),
        rect: CellRect::new(CellPos::new(25, 25), CellSize::ONE),
        bounds: CellRect::new(CellPos::new(24, 25), CellSize::new(2, 1)),
        holds: Holds::Reserved,
    };
    let grunt_fits = |posture| {
        view_arriving(&app, &[reserved], posture, |view| {
            view.fits(grunt, CellPos::new(24, 25))
        })
    };

    assert!(!grunt_fits(Posture::Fixed));
    assert!(grunt_fits(Posture::Resting));
    let tank = registry
        .entity("siege_tank")
        .expect("the demo content defines the type");
    assert!(!view_arriving(
        &app,
        &[reserved],
        Posture::Resting,
        |view| { view.fits(tank, CellPos::new(23, 24)) }
    ));
}

#[test]
fn ghost_measures_crossing_body_by_every_cell_it_spans_on_cell_model() {
    // On the cell model a body crossing from (25, 25) to (24, 25) spans both
    // cells, and contact parts no bodies: a grunt arriving at rest on
    // (24, 25) is refused there even by a body it may clear, as placement
    // refuses it.
    let app = utils::demo_map_app(MovementModel::Cell);
    let registry = app.world().resource::<ContentRegistry>();
    let grunt = registry
        .entity("grunt")
        .expect("the demo content defines the type");
    let crossing = MadeOutFootprint {
        layers: grunt.location.expect("a grunt stands").occupies(),
        rect: CellRect::new(CellPos::new(25, 25), CellSize::ONE),
        bounds: CellRect::new(CellPos::new(24, 25), CellSize::new(2, 1)),
        holds: Holds::Body {
            solidity: Solidity::Solid,
            plane: Plane::Claim,
            parting: Parting::Parts,
        },
    };

    assert!(!view_arriving(
        &app,
        &[crossing],
        Posture::Resting,
        |view| { view.fits(grunt, CellPos::new(24, 25)) }
    ));
}

#[test]
fn ghost_fits_over_what_side_does_not_make_out() {
    let mut app = utils::demo_map_app(MovementModel::Continuous);
    utils::create_entity(app.world_mut(), "barracks", utils::cell(25, 25), Some(1))
        .expect("the demo content defines a barracks");

    // The rival's barracks claims the cells, but nothing of it is made out:
    // the ghost shows the ground as the side knows it, and the click's
    // refusal tells the rest.
    assert!(fits(&app, "barracks", CellPos::new(25, 25), &[]));
}

#[test]
fn ghost_judges_field_rules_on_coverage_overlay_shows() {
    let mut app = utils::demo_map_app(MovementModel::Cell);
    // A rival's pylon powers its cells; the overlay shows only the player's
    // own power.
    utils::create_entity(app.world_mut(), "pylon", utils::cell(20, 20), Some(1))
        .expect("the demo content defines a pylon");
    utils::run_ticks(&mut app, 1);
    let power = app
        .world()
        .resource::<ContentRegistry>()
        .field("power")
        .expect("the demo content defines power");
    let on_enemy_power = [FieldPlacement::Requires {
        field: power,
        of: Relation::Enemy.into(),
        coverage: Coverage::Every,
    }];
    let rect = CellRect::new(CellPos::new(21, 21), CellSize::ONE);

    // The simulation sees the rival's power there; the ghost, shown none of
    // it, judges the rule unmet.
    assert!(fields::rules_allow_in(
        app.world().resource::<FieldGrid>(),
        app.world().resource::<GameSession>(),
        Some(0),
        &on_enemy_power,
        rect,
    ));
    assert!(!with_view(&app, &[], |view| view.allows(&on_enemy_power, rect)));
}

#[test]
fn ghost_reads_no_rival_field_in_cells_side_does_not_see() {
    let mut app = utils::demo_map_app(MovementModel::Cell);
    // A rival's hatchery spreads creep about itself; nothing of player 0's
    // sees there yet.
    utils::create_entity(app.world_mut(), "hatchery", utils::cell(30, 30), Some(1))
        .expect("the demo content defines a hatchery");
    utils::run_ticks(&mut app, 2);
    let creep = app
        .world()
        .resource::<ContentRegistry>()
        .field("creep")
        .expect("the demo content defines creep");
    let off_creep = [FieldPlacement::Forbids { field: creep }];
    let rect = CellRect::new(CellPos::new(31, 34), CellSize::ONE);
    assert!(!fields::rules_allow_in(
        app.world().resource::<FieldGrid>(),
        app.world().resource::<GameSession>(),
        Some(0),
        &off_creep,
        rect,
    ));
    // Unseen, the rival's creep is not the ghost's to read.
    assert!(with_view(&app, &[], |view| view.allows(&off_creep, rect)));

    // Seen, it is.
    utils::create_entity(app.world_mut(), "zealot", utils::cell(31, 36), Some(0))
        .expect("the demo content defines a zealot");
    utils::run_ticks(&mut app, 1);
    assert!(!with_view(&app, &[], |view| view.allows(&off_creep, rect)));
}

#[test]
fn ghost_is_blocked_only_by_what_side_makes_out() {
    let mut app = utils::demo_map_app(MovementModel::Cell);
    let (barracks, _) =
        utils::create_entity(app.world_mut(), "barracks", utils::cell(25, 25), Some(1))
            .expect("the demo content defines a barracks");
    let world = app.world();
    let info = world.get::<EntityInfoComponent>(barracks).expect("placed");
    let location = world.get::<LocationComponent>(barracks).expect("placed");
    let registry = world.resource::<ContentRegistry>();
    let def = registry
        .entity("barracks")
        .expect("the demo content defines a barracks");
    let glimpsed = Sighted(Sighting::Glimpsed);
    let seen = Sighted(Sighting::Seen);

    // Glimpsed, or not drawn, it is not made out and a ghost on its cells
    // fits; seen and drawn, it is, and the ghost does not.
    for (visibility, sighted, fits) in [
        (Visibility::Visible, &glimpsed, true),
        (Visibility::Hidden, &seen, true),
        (Visibility::Visible, &seen, false),
    ] {
        let made_out = input::made_out_footprints(
            registry,
            app.world().resource::<Map>(),
            &input::Yielders::default(),
            [(info, location, &visibility, Some(sighted), None, None)].into_iter(),
        );
        assert_eq!(
            view_over(&app, &made_out, |view| view.fits(def, CellPos::new(25, 25))),
            fits,
            "{visibility:?}"
        );
    }
}

#[test]
fn ghost_of_body_that_claims_no_cells_is_refused_only_by_standing_footprints() {
    // A corpse claims no cells: over a seen grunt, a mover, it shares the
    // grunt's cell and fits; over a seen barracks, a standing footprint, it
    // does not.
    let mut app = utils::demo_map_app(MovementModel::Cell);
    let (grunt, _) = utils::create_entity(app.world_mut(), "grunt", utils::cell(25, 25), Some(1))
        .expect("the demo content defines a grunt");
    let (barracks, _) =
        utils::create_entity(app.world_mut(), "barracks", utils::cell(28, 25), Some(1))
            .expect("the demo content defines a barracks");

    assert!(fits(&app, "corpse", CellPos::new(25, 25), &[grunt]));
    assert!(!fits(&app, "corpse", CellPos::new(28, 25), &[barracks]));
}

#[test]
fn ghost_of_building_is_refused_over_passable_body_another_passable_one_shares() {
    // A corpse is passable: a seen one at (25, 25) keeps a farm off its cell,
    // and another corpse shares it.
    let mut app = utils::demo_map_app(MovementModel::Cell);
    let (corpse, _) = utils::create_entity(app.world_mut(), "corpse", utils::cell(25, 25), None)
        .expect("the demo content defines a corpse");

    assert!(!fits(&app, "farm", CellPos::new(25, 25), &[corpse]));
    assert!(fits(&app, "corpse", CellPos::new(25, 25), &[corpse]));
}

#[test]
fn ghost_of_solid_static_body_is_refused_over_mover_claiming_no_cells() {
    // A seen mover claiming no cells stands at (25, 25): a farm, a solid
    // static footprint, is refused over it; a corpse, a passable one, and a
    // grunt, a mover, are not.
    let app = utils::demo_map_app(MovementModel::Cell);
    let registry = app.world().resource::<ContentRegistry>();
    let def = |name: &str| {
        registry
            .entity(name)
            .expect("the demo content defines the type")
    };
    let layers = def("grunt").location.expect("a grunt stands").occupies();
    let cell = CellRect::new(CellPos::new(25, 25), CellSize::ONE);
    let wisp = MadeOutFootprint {
        layers,
        rect: cell,
        bounds: cell,
        holds: Holds::Body {
            solidity: Solidity::Passable,
            plane: Plane::Claim,
            parting: Parting::Stays,
        },
    };

    assert!(!view_over(&app, &[wisp], |view| view
        .fits(def("farm"), CellPos::new(25, 25))));
    assert!(view_over(&app, &[wisp], |view| view
        .fits(def("corpse"), CellPos::new(25, 25))));
    assert!(view_over(&app, &[wisp], |view| view
        .fits(def("grunt"), CellPos::new(25, 25))));
}

#[test]
fn ghost_refuses_building_across_cliff_and_over_ramp() {
    let mut app = utils::demo_map_app(MovementModel::Continuous);
    explore_east_plateau_edge(&mut app);
    let registry = app.world().resource::<ContentRegistry>();
    let farm = registry
        .entity("farm")
        .expect("the demo content defines a farm");
    let fits = |x, y| with_view(&app, &[], |view| view.fits(farm, CellPos::new(x, y)));

    // The east plateau rises at column 56, its ramp at (55, 28) to (55, 30):
    // a 2×2 at (55, 24) spans the cliff, one at (54, 28) covers the ramp, one
    // at (58, 24) stands on the plateau and one at (52, 24) on low ground.
    assert!(!fits(55, 24));
    assert!(!fits(54, 28));
    assert!(fits(58, 24));
    assert!(fits(52, 24));
}

#[test]
fn ghost_of_mover_stands_across_cliff_only_if_it_crosses_cliffs() {
    let mut app = utils::demo_map_app(MovementModel::Continuous);
    explore_east_plateau_edge(&mut app);
    let registry = app.world().resource::<ContentRegistry>();
    let fits = |name: &str| {
        let def = registry
            .entity(name)
            .expect("the demo content defines the type");
        with_view(&app, &[], |view| view.fits(def, CellPos::new(55, 24)))
    };

    // Anchored at (55, 24), a 2×2 spans low ground and the east plateau.
    assert!(!fits("tank"));
    assert!(fits("stilt_walker"));
}

#[test]
fn ghost_reads_no_terrain_side_has_never_explored() {
    // Nobody of player 0's has been near the east plateau's edge: a farm
    // across its cliff at (55, 24) is unknown ground, taken as taking it.
    let app = utils::demo_map_app(MovementModel::Continuous);
    let farm = app
        .world()
        .resource::<ContentRegistry>()
        .entity("farm")
        .expect("the demo content defines a farm");

    assert!(with_view(&app, &[], |view| view.fits(farm, CellPos::new(55, 24))));
}

#[test]
fn ghost_judges_terrain_of_footprints_explored_cells_alone() {
    // Player 0 has explored the farm's top row at (55, 24) and (56, 24),
    // across the east plateau's cliff, and nothing below it: what it knows is
    // already on two levels, so the farm is refused there.
    let mut app = utils::demo_map_app(MovementModel::Continuous);
    {
        let mut fog = app.world_mut().resource_mut::<VisibilityGrid>();
        fog.reveal(0, 55, 24);
        fog.reveal(0, 56, 24);
    }
    let farm = app
        .world()
        .resource::<ContentRegistry>()
        .entity("farm")
        .expect("the demo content defines a farm");

    assert!(!with_view(&app, &[], |view| view.fits(farm, CellPos::new(55, 24))));
}

#[test]
fn ghost_refuses_explored_cells_on_two_levels() {
    // A 4×4 big rock at (54..57, 24..27) across the east plateau's cliff, and
    // player 0 has explored only its two top corners: the lowland's (54, 24)
    // and the plateau's (57, 24) each take a cell of it, but lie on two
    // levels, so the rock is refused.
    let mut app = utils::demo_map_app(MovementModel::Continuous);
    {
        let mut fog = app.world_mut().resource_mut::<VisibilityGrid>();
        fog.reveal(0, 54, 24);
        fog.reveal(0, 57, 24);
    }
    let rock = app
        .world()
        .resource::<ContentRegistry>()
        .entity("big_rock")
        .expect("the demo content defines a big rock");

    assert!(!with_view(&app, &[], |view| view.fits(rock, CellPos::new(54, 24))));
}

#[test]
fn ghost_running_off_map_never_fits() {
    // A farm whose east column runs past the map's last column is refused,
    // however little of it the side has explored.
    let app = utils::demo_map_app(MovementModel::Continuous);
    let last = app.world().resource::<Map>().nav_grid().width() - 1;
    let farm = app
        .world()
        .resource::<ContentRegistry>()
        .entity("farm")
        .expect("the demo content defines a farm");

    assert!(!with_view(&app, &[], |view| view.fits(farm, CellPos::new(last, 10))));
}

#[test]
fn builder_gets_out_of_way_when_it_walks_or_leaves_grid() {
    // A peon attaches to its site, a drone is consumed by it, a peasant and a
    // probe walk; a command center stays in the open and a tunnel leaves its
    // site to itself, neither walking; a corpse builds nothing.
    let app = utils::demo_map_app(MovementModel::Cell);
    let registry = app.world().resource::<ContentRegistry>();
    let gets_out = |name: &str| {
        input::gets_out_of_way(
            registry
                .entity(name)
                .expect("the demo content defines the type"),
        )
    };

    for name in ["peon", "drone", "peasant", "probe"] {
        assert!(gets_out(name), "{name}");
    }
    for name in ["command_center", "tunnel", "corpse"] {
        assert!(!gets_out(name), "{name}");
    }
}

#[test]
fn ghost_reads_cells_of_units_making_way_as_free() {
    // While a building, a warp-in or a summon is being placed, the local
    // player's own idle grunt and its grunt walking off are noted as clearing
    // the ground, and the ghost reads their cells as free; an enemy's grunt
    // and an own grunt standing its ground are not. Nothing is noted while
    // another order is armed, and on the cell model contact parts no one.
    let mut app = utils::demo_map_app(MovementModel::Cell);
    app.init_resource::<input::InputMode>()
        .init_resource::<input::Yielders>();
    let (_, idle) =
        utils::create_entity(app.world_mut(), "grunt", utils::cell(25, 25), Some(0)).unwrap();
    // The enemy's grunt stands well out of the others' notice, so none of
    // them takes it on while the commands land.
    let (_, enemy) =
        utils::create_entity(app.world_mut(), "grunt", utils::cell(45, 25), Some(1)).unwrap();
    let (_, standing) =
        utils::create_entity(app.world_mut(), "grunt", utils::cell(29, 25), Some(0)).unwrap();
    let (_, walking) =
        utils::create_entity(app.world_mut(), "grunt", utils::cell(25, 29), Some(0)).unwrap();
    utils::select(&mut app, standing, SelectMode::Replace);
    utils::push_command(
        &mut app,
        PlayerCommand::SetStance {
            stance: Stance::StandGround,
        },
    );
    utils::select(&mut app, walking, SelectMode::Replace);
    utils::push_command(
        &mut app,
        PlayerCommand::Move {
            target: utils::pos(25, 40),
            flush: true,
        },
    );
    utils::run_ticks(&mut app, utils::APPLY + 1);

    let raise_burrow = app
        .world()
        .resource::<ContentRegistry>()
        .skill("raise_burrow")
        .expect("the demo content defines the skill");
    let mut noted = |mode: input::InputMode| {
        *app.world_mut().resource_mut::<input::InputMode>() = mode;
        app.world_mut()
            .run_system_once(input::note_yielding)
            .expect("the noting runs");
        let yielders = app.world().resource::<input::Yielders>();
        (yielders.clearing.clone(), yielders.parting.clone())
    };
    let none = (vec![], vec![]);
    let noted_clearing = (vec![idle, walking], vec![]);
    assert_eq!(noted(input::InputMode::Normal), none);
    assert_eq!(
        noted(input::InputMode::Targeting(input::TargetedOrder::Attack)),
        none
    );
    assert_eq!(
        noted(input::InputMode::PlacingWarp("grunt".to_string())),
        noted_clearing
    );
    assert_eq!(
        noted(input::InputMode::Targeting(input::TargetedOrder::Skill(
            raise_burrow
        ))),
        noted_clearing
    );
    assert_eq!(
        noted(input::InputMode::PlacingBuild("farm".to_string())),
        noted_clearing
    );
    let yielders = input::Yielders {
        clearing: noted_clearing.0,
        parting: noted_clearing.1,
    };

    let world = app.world_mut();
    let registry = world.resource::<ContentRegistry>();
    let grunt = registry.type_id("grunt").expect("the demo has grunts");
    let ignores = |id| input::ghost_ignores(registry, None, &yielders, id, grunt);
    assert!(ignores(idle));
    assert!(ignores(walking));
    assert!(!ignores(standing));
    assert!(!ignores(enemy));
}

#[test]
fn ghost_notes_own_bodies_contact_parts_from_warp_in() {
    // On the continuous model a grunt warped in arrives fixed: contact parts
    // it from the local player's own idle grunt and its grunt walking off,
    // which it may clear, and from no grunt standing its ground nor any
    // enemy's.
    let mut app = utils::demo_map_app(MovementModel::Continuous);
    app.init_resource::<input::InputMode>()
        .init_resource::<input::Yielders>();
    let (_, idle) =
        utils::create_entity(app.world_mut(), "grunt", utils::cell(25, 25), Some(0)).unwrap();
    let (_, enemy) =
        utils::create_entity(app.world_mut(), "grunt", utils::cell(45, 25), Some(1)).unwrap();
    let (_, standing) =
        utils::create_entity(app.world_mut(), "grunt", utils::cell(29, 25), Some(0)).unwrap();
    let (_, walking) =
        utils::create_entity(app.world_mut(), "grunt", utils::cell(25, 29), Some(0)).unwrap();
    utils::select(&mut app, standing, SelectMode::Replace);
    utils::push_command(
        &mut app,
        PlayerCommand::SetStance {
            stance: Stance::StandGround,
        },
    );
    utils::select(&mut app, walking, SelectMode::Replace);
    utils::push_command(
        &mut app,
        PlayerCommand::Move {
            target: utils::pos(25, 40),
            flush: true,
        },
    );
    utils::run_ticks(&mut app, utils::APPLY + 1);

    *app.world_mut().resource_mut::<input::InputMode>() =
        input::InputMode::PlacingWarp("grunt".to_string());
    app.world_mut()
        .run_system_once(input::note_yielding)
        .expect("the noting runs");

    let parting = &app.world().resource::<input::Yielders>().parting;
    assert_eq!(*parting, vec![idle, walking]);
    assert!(!parting.contains(&standing));
    assert!(!parting.contains(&enemy));
}

#[test]
fn ghost_notes_bodies_contact_parts_from_summon_arriving_at_rest() {
    // On the continuous model a loner — a grunt jostling enemies alone — is
    // summoned standing, so it arrives at rest. Contact parts it from the
    // local player's own idle grunt, which may push it, and from an own grunt
    // standing its ground, which it gives way to; never from an own idle
    // loner, the two meeting neither way, both at rest.
    let mut app = utils::demo_map_app(MovementModel::Continuous);
    app.init_resource::<input::InputMode>()
        .init_resource::<input::Yielders>();
    let call_loner = {
        let mut registry = app.world_mut().resource_mut::<ContentRegistry>();
        let mut loner = registry
            .entity("grunt")
            .expect("the demo content defines a grunt")
            .clone();
        loner.name = "loner".to_string();
        loner.movement = loner
            .movement
            .map(|movement| MovementDef::new(movement.precedence(), Relation::Enemy.into()));
        registry.register(loner);
        let loner = registry.type_id("loner").expect("the loner is registered");
        let raise_burrow = registry
            .skill("raise_burrow")
            .expect("the demo content defines the skill");
        let mut skill = registry
            .skill_def(raise_burrow)
            .expect("the skill is defined")
            .clone();
        let SkillCaster::Entity {
            effect:
                EntityCastEffect::Summon {
                    entity_type,
                    arrives,
                    ..
                },
            ..
        } = &mut skill.caster
        else {
            panic!("raising a burrow summons it");
        };
        *entity_type = loner;
        *arrives = SummonArrival::Standing;
        registry.register_skill("call_loner", skill)
    };
    let (_, idle) =
        utils::create_entity(app.world_mut(), "grunt", utils::cell(25, 25), Some(0)).unwrap();
    let (_, standing) =
        utils::create_entity(app.world_mut(), "grunt", utils::cell(29, 25), Some(0)).unwrap();
    let (_, loner) =
        utils::create_entity(app.world_mut(), "loner", utils::cell(25, 29), Some(0)).unwrap();
    utils::select(&mut app, standing, SelectMode::Replace);
    utils::push_command(
        &mut app,
        PlayerCommand::SetStance {
            stance: Stance::StandGround,
        },
    );
    utils::run_ticks(&mut app, utils::APPLY + 1);

    *app.world_mut().resource_mut::<input::InputMode>() =
        input::InputMode::Targeting(input::TargetedOrder::Skill(call_loner));
    app.world_mut()
        .run_system_once(input::note_yielding)
        .expect("the noting runs");

    let parting = &app.world().resource::<input::Yielders>().parting;
    assert_eq!(*parting, vec![idle, standing]);
    assert!(!parting.contains(&loner));
}

//
// ─── Overbuild snap ───────────────────────────────────────────────────────────
//

#[test]
fn ghost_snaps_to_seen_source_under_cursor_and_to_no_other() {
    let mut app = utils::demo_map_app(MovementModel::Continuous);
    // The mine spans (10, 20) to (11, 21): a cursor on its far cell snaps to
    // its origin, one beside it to nothing.
    let (mine, _) = utils::create_entity(app.world_mut(), "gold_mine", utils::cell(10, 20), None)
        .expect("the demo content defines a gold mine");

    let seen = Sighted(Sighting::Seen);
    assert_eq!(
        snap(&app, mine, "gold_mine", CellPos::new(11, 21), &seen),
        Some(CellPos::new(10, 20))
    );
    assert_eq!(
        snap(&app, mine, "gold_mine", CellPos::new(12, 21), &seen),
        None
    );
    assert_eq!(
        snap(&app, mine, "barracks", CellPos::new(11, 21), &seen),
        None,
        "only a source of the overbuilt type snaps"
    );
    assert_eq!(
        snap(
            &app,
            mine,
            "gold_mine",
            CellPos::new(11, 21),
            &Sighted(Sighting::Glimpsed)
        ),
        None,
        "a source the perspective does not see is not snapped to"
    );
}

/// A snap reads the cells a body holds, not its declared look: a tusker
/// (a 3×3 look on a body of radius 0.5) at the map's left edge holds the one
/// cell (0, 30) on a continuous map, so a cursor there snaps to it and one a
/// cell over, inside the look, does not.
#[test]
fn ghost_snaps_to_cells_body_holds_at_map_edge() {
    let mut app = utils::demo_map_app(MovementModel::Continuous);
    let (tusker, _) = utils::create_entity(app.world_mut(), "tusker", utils::cell(0, 30), Some(0))
        .expect("the demo content defines a tusker");

    let seen = Sighted(Sighting::Seen);
    assert_eq!(
        snap(&app, tusker, "tusker", CellPos::new(0, 30), &seen),
        Some(CellPos::new(0, 30))
    );
    assert_eq!(
        snap(&app, tusker, "tusker", CellPos::new(1, 30), &seen),
        None
    );
}

#[test]
fn ghost_snapped_to_source_fits_only_as_its_field_rules_say() {
    let mut app = utils::demo_map_app(MovementModel::Continuous);
    let (mine, _) = utils::create_entity(app.world_mut(), "gold_mine", utils::cell(10, 20), None)
        .expect("the demo content defines a gold mine");
    let world = app.world();
    let registry = world.resource::<ContentRegistry>();
    let creep = registry
        .field("creep")
        .expect("the demo content defines creep");
    // A refinery that must stand on creep, where no creep lies.
    let mut def = registry
        .entity("refinery")
        .expect("the demo content defines a refinery")
        .clone();
    def.field_placement = vec![FieldPlacement::Requires {
        field: creep,
        of: Relations::EVERY,
        coverage: Coverage::Every,
    }];
    let info = world.get::<EntityInfoComponent>(mine).expect("placed");
    let location = world.get::<LocationComponent>(mine).expect("placed");
    let seen = Sighted(Sighting::Seen);

    assert_eq!(
        with_view(&app, &[], |view| view.placed(
            &def,
            CellPos::new(11, 21),
            [(info, location, &Visibility::Visible, Some(&seen))]
        )),
        (CellPos::new(10, 20), false)
    );
}

#[test]
fn ghost_of_type_raised_over_source_stands_on_seen_source_under_cursor() {
    let mut app = utils::demo_map_app(MovementModel::Continuous);
    let (mine, _) = utils::create_entity(app.world_mut(), "gold_mine", utils::cell(10, 20), None)
        .expect("the demo content defines a gold mine");
    let world = app.world();
    let def = world
        .resource::<ContentRegistry>()
        .entity("refinery")
        .expect("the demo content defines a refinery");
    let info = world.get::<EntityInfoComponent>(mine).expect("placed");
    let location = world.get::<LocationComponent>(mine).expect("placed");
    let seen = Sighted(Sighting::Seen);
    let sources = || [(info, location, &Visibility::Visible, Some(&seen))];

    // On the mine's far cell it stands on the mine and fits; beside the mine,
    // on open ground, it stays under the cursor and does not.
    assert_eq!(
        with_view(&app, &[], |view| view.placed(
            def,
            CellPos::new(11, 21),
            sources()
        )),
        (CellPos::new(10, 20), true)
    );
    assert_eq!(
        with_view(&app, &[], |view| view.placed(
            def,
            CellPos::new(20, 20),
            sources()
        )),
        (CellPos::new(20, 20), false)
    );
}

//
// ─── Right-click ──────────────────────────────────────────────────────────────
//

#[test]
fn right_click_sets_rally_of_rising_mover_and_moves_standing_one() {
    let mut app = utils::demo_map_app(MovementModel::Cell);
    let (_, rising_id) =
        utils::create_rising(app.world_mut(), "zealot", utils::cell(20, 20), Some(0))
            .expect("the demo content defines a zealot");
    let (_, standing) =
        utils::create_entity(app.world_mut(), "zealot", utils::cell(24, 20), Some(0))
            .expect("the demo content defines a zealot");

    // A mover still rising moves only once it has risen: the click names where
    // it goes then.
    utils::select(&mut app, rising_id, SelectMode::Replace);
    utils::run_ticks(&mut app, utils::APPLY);
    let commands = right_click(&mut app);
    assert_matches!(
        commands.as_slice(),
        [PlayerCommand::SetRallyPoint { entity, target: Some(RallyTarget::Position(_)) }]
            if *entity == rising_id
    );

    utils::select(&mut app, standing, SelectMode::Replace);
    utils::run_ticks(&mut app, utils::APPLY);
    let commands = right_click(&mut app);
    assert_matches!(commands.as_slice(), [PlayerCommand::Move { .. }]);
}

//
// ─── Warp click ───────────────────────────────────────────────────────────────
//

#[test]
fn warp_click_goes_to_first_selected_gate_that_may_warp() {
    let mut app = warp_app();
    let (cooling, cooling_id) = warp_gate(&mut app, 20, Some(0));
    let (_, ready_id) = warp_gate(&mut app, 26, Some(0));
    utils::run_ticks(&mut app, 1);
    // The first gate selected still cools down from a warp of its own.
    app.world_mut()
        .get_mut::<WarpComponent>(cooling)
        .expect("a warp gate keeps its cooldown")
        .ready_at = u32::MAX;
    app.world_mut()
        .resource_mut::<Selection>()
        .set(0, vec![cooling_id, ready_id]);

    let commands = click_warp(&mut app, cooling_id);
    assert_matches!(
        commands.as_slice(),
        [PlayerCommand::WarpIn { warper, .. }] if *warper == ready_id
    );
}

#[test]
fn second_warp_click_before_landing_goes_to_next_ready_gate() {
    let mut app = warp_app();
    let (_, first) = warp_gate(&mut app, 20, Some(0));
    let (_, second) = warp_gate(&mut app, 26, Some(0));
    utils::run_ticks(&mut app, 1);
    app.world_mut()
        .resource_mut::<Selection>()
        .set(0, vec![first, second]);

    // Each click within the same tick goes to a gate not yet given one; with
    // both given one, the third goes to the leader, whose refusal the
    // simulation answers.
    let warpers: Vec<SimulationId> = (0..3)
        .flat_map(|_| click_warp(&mut app, first))
        .map(|command| match command {
            PlayerCommand::WarpIn { warper, .. } => warper,
            other => panic!("a warp click gives only a warp-in, not {other:?}"),
        })
        .collect();
    assert_eq!(warpers, vec![first, second, first]);
}

#[test]
fn warp_click_offers_leader_first() {
    let mut app = warp_app();
    let (_, leader) = warp_gate(&mut app, 20, Some(0));
    let (_, other) = warp_gate(&mut app, 26, Some(0));
    utils::run_ticks(&mut app, 1);
    app.world_mut()
        .resource_mut::<Selection>()
        .set(0, vec![other, leader]);

    let commands = click_warp(&mut app, leader);
    assert_matches!(
        commands.as_slice(),
        [PlayerCommand::WarpIn { warper, .. }] if *warper == leader
    );
}

#[test]
fn sent_warp_is_in_flight_until_its_tick_has_surely_run() {
    let sent = input::SentWarp {
        warper: SimulationId(1),
        tick: 10,
        cooldown_end: 0,
    };
    // Sent at tick 10, its command lands by tick 10 + SYNC_LATENCY (2) = 12
    // and has surely run by the tick after it, 13.
    assert_eq!(
        (sent.in_flight(10), sent.in_flight(13), sent.in_flight(14)),
        (true, true, false)
    );
}

#[test]
fn warp_candidates_return_to_gate_whose_cooldown_moved() {
    let mut app = warp_app();
    let (first, first_id) = warp_gate(&mut app, 20, Some(0));
    let (second, second_id) = warp_gate(&mut app, 26, Some(0));
    utils::run_ticks(&mut app, 1);
    app.world_mut()
        .resource_mut::<Selection>()
        .set(0, vec![first_id, second_id]);
    let tick = app.world().resource::<GameSession>().tick();
    let ready_at = app
        .world()
        .get::<WarpComponent>(first)
        .expect("a warp gate keeps its cooldown")
        .ready_at;
    let mut sent = |cooldown_end| {
        app.world_mut().resource_mut::<input::WarpsSent>().0 = vec![input::SentWarp {
            warper: first_id,
            tick,
            cooldown_end,
        }];
        input::warp_candidates(app.world(), 0, first_id)
    };

    // Given a warp-in this tick, the first gate is passed over while its
    // cooldown holds as it was; once the cooldown has moved — its command
    // landed — it is offered again.
    assert_eq!(sent(ready_at), vec![second]);
    assert_eq!(sent(ready_at + 1), vec![first, second]);
}

#[test]
fn warp_click_skips_rival_gate_in_selection() {
    let mut app = warp_app();
    let (cooling, leader) = warp_gate(&mut app, 20, Some(0));
    let (_, rival) = warp_gate(&mut app, 30, Some(1));
    // The rival's own pylon powers its gate, which stands ready.
    utils::create_entity(app.world_mut(), "pylon", utils::cell(32, 23), Some(1))
        .expect("the demo content defines a pylon");
    utils::run_ticks(&mut app, 1);
    app.world_mut()
        .get_mut::<WarpComponent>(cooling)
        .expect("a warp gate keeps its cooldown")
        .ready_at = u32::MAX;
    app.world_mut()
        .resource_mut::<Selection>()
        .set(0, vec![leader, rival]);

    // Only the player's own gates are offered the warp-in: the cooling leader
    // is given it.
    let commands = click_warp(&mut app, leader);
    assert_matches!(
        commands.as_slice(),
        [PlayerCommand::WarpIn { warper, .. }] if *warper == leader
    );
}

//
// ─── Live input and the UI under the pointer ──────────────────────────────────
//

#[test]
fn input_is_live_only_in_game_while_local_seat_commands() {
    for (role, state, watching, live) in [
        (LocalRole::Player(0), GameState::InGame, false, true),
        (LocalRole::Observer, GameState::InGame, false, false),
        (LocalRole::Player(0), GameState::Menu, false, false),
        (LocalRole::Player(0), GameState::Lobby, false, false),
        // A replay watched from a seat that played.
        (LocalRole::Player(0), GameState::InGame, true, false),
    ] {
        let mut app = utils::demo_map_app_as(role, MovementModel::Cell);
        app.add_plugins(StatesPlugin);
        app.insert_state(state);
        if watching {
            playback::install_per_game(app.world_mut(), empty_replay());
        }

        let judged = app
            .world_mut()
            .run_system_once(input::input_live)
            .expect("the condition runs");
        assert_eq!(judged, live, "{role:?} in {state:?}, watching {watching}");
    }
}

#[test]
fn input_goes_quiet_once_game_has_result() {
    let mut app = utils::demo_map_app(MovementModel::Cell);
    app.add_plugins(StatesPlugin);
    app.insert_state(GameState::InGame);
    let judge = |app: &mut App| {
        [
            app.world_mut().run_system_once(input::input_live),
            app.world_mut().run_system_once(input::commands_live),
        ]
        .map(|judged| judged.expect("the condition runs"))
    };
    assert_eq!(judge(&mut app), [true, true]);

    app.world_mut()
        .resource_mut::<GameSession>()
        .finish(GameResult::Victory {
            winner: Winner::Player(0),
        });

    // The winner still plays, but commands nothing.
    assert!(app.world().resource::<GameSession>().local_plays());
    assert_eq!(judge(&mut app), [false, false]);
}

#[test]
fn map_click_is_left_to_hovered_or_held_ui() {
    for (hovered, held, over_ui) in [
        (false, false, false),
        (true, false, true),
        // The pointer slid off a button still held down.
        (false, true, true),
    ] {
        let mut app = App::new();
        let mut node = app.world_mut().spawn(Hovered(hovered));
        if held {
            node.insert(Pressed);
        }

        let judged = app
            .world_mut()
            .run_system_once(|pointed: input::Pointed| input::pointer_over_ui(&pointed))
            .expect("the check runs");
        assert_eq!(judged, over_ui, "hovered {hovered}, held {held}");
    }
}

//
// ─── Helpers ──────────────────────────────────────────────────────────────────
//

/// Whether the ghost of `type_name` anchored at the cell shows as fitting for
/// player 0, who makes out `made_out` alone.
fn fits(app: &App, type_name: &str, anchor: CellPos, made_out: &[Entity]) -> bool {
    let def = app
        .world()
        .resource::<ContentRegistry>()
        .entity(type_name)
        .expect("the demo content defines the type");
    with_view(app, made_out, |view| view.fits(def, anchor))
}

/// What `judge` answers of player 0's placement ghost view, `made_out` the
/// only entities it makes out.
fn with_view<R>(app: &App, made_out: &[Entity], judge: impl FnOnce(&input::GhostView) -> R) -> R {
    let world = app.world();
    let registry = world.resource::<ContentRegistry>();
    let seen = Sighted(Sighting::Seen);
    let entities = made_out.iter().map(|&entity| {
        let info = world
            .get::<EntityInfoComponent>(entity)
            .expect("a placed entity");
        let location = world
            .get::<LocationComponent>(entity)
            .expect("a placed entity");
        (
            info,
            location,
            &Visibility::Visible,
            Some(&seen),
            world.get::<AttachedComponent>(entity),
            world.get::<MorphComponent>(entity),
        )
    });
    let footprints = input::made_out_footprints(
        registry,
        world.resource::<Map>(),
        &input::Yielders::default(),
        entities,
    );
    view_over(app, &footprints, judge)
}

/// What `judge` answers of player 0's placement ghost view, `made_out` the
/// only footprints it makes out.
fn view_over<R>(
    app: &App,
    made_out: &[MadeOutFootprint],
    judge: impl FnOnce(&input::GhostView) -> R,
) -> R {
    view_arriving(app, made_out, Posture::Fixed, judge)
}

/// What `judge` answers of player 0's placement ghost view of a body arriving
/// in `posture`, `made_out` the only footprints it makes out.
fn view_arriving<R>(
    app: &App,
    made_out: &[MadeOutFootprint],
    posture: Posture,
    judge: impl FnOnce(&input::GhostView) -> R,
) -> R {
    let world = app.world();
    let registry = world.resource::<ContentRegistry>();
    judge(&input::GhostView {
        map: world.resource::<Map>(),
        registry,
        fields: world.resource::<FieldGrid>(),
        fog: world.resource::<VisibilityGrid>(),
        session: world.resource::<GameSession>(),
        player: 0,
        made_out,
        posture,
    })
}

/// What the ghost snaps to for `source` under `cursor`, the source stamped as
/// `sighted` and drawn.
fn snap(
    app: &App,
    source: Entity,
    over: &str,
    cursor: CellPos,
    sighted: &Sighted,
) -> Option<CellPos> {
    let world = app.world();
    let info = world
        .get::<EntityInfoComponent>(source)
        .expect("a placed source");
    let location = world
        .get::<LocationComponent>(source)
        .expect("a placed source");
    let standing = world.resource::<ContentRegistry>().def(info.type_id());
    input::snaps_to(
        over,
        cursor,
        world.resource::<Map>(),
        info,
        location,
        standing,
        &Visibility::Visible,
        Some(sighted),
    )
}

/// The commands a right-click on open ground asks of the local selection.
fn right_click(app: &mut App) -> Vec<PlayerCommand> {
    app.world_mut().insert_resource(PendingInput::default());
    app.world_mut()
        .run_system_once(
            |session: Res<GameSession>,
             selection: Res<Selection>,
             registry: Res<ContentRegistry>,
             holders: Query<(
                &EntityInfoComponent,
                &OwnerComponent,
                Option<&RallyPointComponent>,
                Has<RisingComponent>,
            )>,
             mut pending: ResMut<PendingInput>| {
                input::issue_orders_at(
                    Vec2::new(28.0 * 32.0, -20.0 * 32.0),
                    None,
                    true,
                    &session,
                    &selection,
                    &registry,
                    &holders,
                    &mut pending,
                );
            },
        )
        .expect("the right-click runs");
    app.world().resource::<PendingInput>().queued().to_vec()
}

/// The demo map with 500 gold for player 0, a pylon powering warp gates
/// placed along row 20, and no warp-in clicked or given yet.
fn warp_app() -> App {
    let mut app = utils::demo_map_app(MovementModel::Cell);
    // Warp gates stand idle unpowered.
    utils::create_entity(app.world_mut(), "pylon", utils::cell(24, 23), Some(0))
        .expect("the demo content defines a pylon");
    utils::run_ticks(&mut app, 1);
    app.world_mut()
        .resource_mut::<PlayerResources>()
        .add(0, "gold", 500);
    app.world_mut().insert_resource(PendingInput::default());
    app.world_mut().init_resource::<input::WarpsSent>();
    app
}

/// A warp gate of `owner` at `(x, 20)`.
fn warp_gate(app: &mut App, x: u32, owner: Option<u8>) -> (Entity, SimulationId) {
    utils::create_entity(app.world_mut(), "warp_gate", utils::cell(x, 20), owner)
        .expect("the demo content defines a warp gate")
}

/// Clicks a zealot's warp-in led by `leading`, and returns the commands the
/// click gave.
fn click_warp(app: &mut App, leading: SimulationId) -> Vec<PlayerCommand> {
    let before = app.world().resource::<PendingInput>().queued().len();
    app.world_mut()
        .insert_resource(input::WarpClick(Some(input::Warp {
            leading,
            type_name: "zealot".into(),
            anchor: utils::cell(22, 24),
        })));
    app.world_mut()
        .run_system_once(input::issue_warp)
        .expect("the warp click runs");
    app.world().resource::<PendingInput>().queued()[before..].to_vec()
}

/// Has player 0 explore the east plateau's west edge, around (55, 26), by
/// standing a grunt of its own beside it for a tick.
fn explore_east_plateau_edge(app: &mut App) {
    utils::create_entity(app.world_mut(), "grunt", utils::cell(52, 26), Some(0))
        .expect("the demo content defines a grunt");
    utils::run_ticks(app, 1);
}

/// A recording that holds its header and no tick.
fn empty_replay() -> Replay {
    let buffer = SharedBuffer::default();
    let header = ReplayHeader::new(
        RecordedGame::Scenario("empty".to_string()),
        MovementModel::Cell,
        Projection::Isometric,
    );
    Recorder::new(buffer.clone(), &header).expect("start recording");
    Replay::read(buffer.bytes().as_slice()).expect("read replay")
}
