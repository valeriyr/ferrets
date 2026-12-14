//! Debug overlay: a live input/sim readout, gizmos, and sandbox spawn.

use bevy::{prelude::*, window::PrimaryWindow};

use ferrets_bevy::{
    content::registry::ContentRegistry,
    geometry::{
        cell_pos::CellPos, cell_rect::CellRect, cell_size::CellSize, projection::Projection,
        shape::Shape,
    },
    input::PendingInput,
    math::{FixedU64, fixed_uvec2::FixedUVec2},
    navgrid::{layer_id::LayerId, layer_mask::LayerMask, slope::Slope},
    physics::body::{Bearing, Precedence, Rank},
    simulation::{
        command::{PlayerCommand, SkillTarget},
        components::{
            dying::RemainsComponent, entity_info::EntityInfoComponent, location::LocationComponent,
            movement::MoveComponent, order_queue::OrderQueueComponent, patrol::PatrolComponent,
        },
        entity_def,
        entity_index::EntityIndex,
        form::Form,
        grid_mark::Plane,
        map::Map,
        movement_model::MovementModel,
        order::{AttackTarget, BuildTask, MoveGoal, Order},
        selection::Selection,
        session::GameSession,
        visibility::VisibilityGrid,
    },
    tick::TickPacing,
};
use ferrets_demo_content::maps;

use crate::{
    hud,
    input::{self, Clicked, InputMode},
    render::{self, FogReveal, Smoothing},
    sound::Muted,
    states::InGameUi,
    time,
};

/// Toggleable debug options.
#[derive(Resource)]
pub struct DebugState {
    /// Draw the debug overlay — navigation grid and order lines.
    pub grid: bool,
    /// Which navigation layer the occupancy fill shows, by registered name.
    /// Cycled with `F3`, because the layers hide each other: a flier's claim and
    /// the ground under it are different planes of the same cells.
    pub layer: String,
    /// Type spawned.
    pub spawn_type: String,
}

impl Default for DebugState {
    fn default() -> Self {
        Self {
            grid: true,
            layer: maps::GROUND.into(),
            spawn_type: "archer".into(),
        }
    }
}

/// How many selected entities the readout names outright before it falls back to
/// counting them.
const NAMED_SELECTION: usize = 6;

/// The overlay's color for a free or working body at the demo's default
/// precedence or below.
pub const FREE_BODY: Color = Color::srgb(0.35, 0.9, 1.0);

/// The overlay's color for a free or working body above the demo's default
/// precedence: the boss.
pub const ABOVE_BODY: Color = Color::srgb(0.7, 0.45, 1.0);

/// The overlay's color for a body standing its ground.
pub const PLANTED_BODY: Color = Color::srgb(0.8, 0.4, 0.1);

/// The overlay's color for a body contact moves by nothing.
pub const FIXED_BODY: Color = Color::srgb(0.6, 0.6, 0.6);

#[derive(Component)]
pub struct DebugText;

/// Spawns the debug readout.
pub fn set_up_debug(mut commands: Commands) {
    commands.spawn((
        InGameUi,
        DebugText,
        Text::new(""),
        TextFont {
            font_size: FontSize::Px(14.0),
            ..default()
        },
        TextColor(Color::srgb(0.6, 0.9, 1.0)),
        Node {
            position_type: PositionType::Absolute,
            // Below the resource and supply lines (top 8 and 34).
            top: Val::Px(60.0),
            left: Val::Px(10.0),
            ..default()
        },
    ));
}

/// Toggles the debug overlay, and cycles which navigation layer its occupancy
/// fill shows.
pub fn toggle_debug(
    keys: Res<ButtonInput<KeyCode>>,
    registry: Res<ContentRegistry>,
    mut debug: ResMut<DebugState>,
) {
    if keys.just_pressed(KeyCode::F1) {
        debug.grid.toggle();
    }
    if keys.just_pressed(KeyCode::F3) {
        // Registered layers in name order, so the cycle is stable across runs.
        let names: Vec<&str> = registry.layers().map(|(name, _)| name).collect();
        if let Some(next) = names
            .iter()
            .position(|&name| name == debug.layer)
            .map(|at| names[(at + 1) % names.len()])
            .or_else(|| names.first().copied())
        {
            debug.layer = next.to_string();
        }
    }
}

/// Spawns the debug unit for the local player at the cursor cell, via the
/// `Spawn` command (deterministic command pipeline).
pub fn spawn_debug(
    keys: Res<ButtonInput<KeyCode>>,
    debug: Res<DebugState>,
    mut pending: ResMut<PendingInput>,
    windows: Query<&Window, With<PrimaryWindow>>,
    cameras: Query<(&Camera, &GlobalTransform), With<Camera2d>>,
) {
    if !keys.just_pressed(KeyCode::F2) {
        return;
    }
    if let Some((x, y)) = cursor_cell(&windows, &cameras) {
        pending.push(PlayerCommand::Spawn {
            type_name: debug.spawn_type.clone(),
            position: CellPos::new(x, y).middle(),
        });
    }
}

/// Updates the diagnostic readout (cursor cell, hovered entity, mouse, selection, etc).
pub fn debug_readout(
    mouse: Res<ButtonInput<MouseButton>>,
    session: Res<GameSession>,
    fixed: Res<Time<Fixed>>,
    pacing: Res<TickPacing>,
    selection: Res<Selection>,
    mode: Res<InputMode>,
    map: Res<Map>,
    registry: Res<ContentRegistry>,
    debug: Res<DebugState>,
    smoothing: Res<Smoothing>,
    muted: Res<Muted>,
    windows: Query<&Window, With<PrimaryWindow>>,
    cameras: Query<(&Camera, &GlobalTransform), With<Camera2d>>,
    entities: Query<(
        &EntityInfoComponent,
        &LocationComponent,
        Option<&Visibility>,
        Option<&render::Sighted>,
        Has<RemainsComponent>,
    )>,
    mut text: Query<&mut Text, With<DebugText>>,
) {
    let cell = cursor_cell(&windows, &cameras);
    let cell_str = cell.map_or_else(|| "-".to_string(), |(x, y)| format!("({x},{y})"));

    // What a click there would select: the hit-test selection uses, never a
    // fogged entity or a shimmer.
    let hover = cursor_world(&windows, &cameras)
        .and_then(|world| input::entity_at(world, Clicked::Standing, &registry, &map, &entities))
        .and_then(|id| entities.iter().find(|(info, ..)| info.id() == id))
        .map(|(info, ..)| format!("{} #{}", hud::pretty_name(info.type_name()), info.id().0));
    let hover_str = hover.as_deref().unwrap_or("-");
    let ground_str = cell.map_or_else(
        || "Terrain: -".to_string(),
        |(x, y)| ground_text(&map, &registry, CellPos::new(x, y)),
    );

    // Named by simulation id rather than counted: a report about one unit of a
    // crowd has to be able to say which, and the cursor reaches what the
    // selection cannot — an enemy's, a neutral's, a seam's. Past a handful the
    // ids stop being readable and stop fitting, so the count is what the line
    // carries and hovering names the one that matters.
    let selected = session
        .local_player()
        .map_or(&[][..], |local| selection.get(local));
    let selection_str = match selected {
        [] => "-".to_string(),
        ids if ids.len() <= NAMED_SELECTION => ids
            .iter()
            .map(|id| format!("#{}", id.0))
            .collect::<Vec<_>>()
            .join(" "),
        ids => format!("{} units", ids.len()),
    };
    let mode_str = match &*mode {
        InputMode::Normal => "Normal",
        InputMode::PlacingBuild(_) => "Placing",
        InputMode::PlacingWarp(_) => "Warping",
        InputMode::Targeting(_) => "Targeting",
    };

    let model_str = match map.movement_model() {
        MovementModel::Cell => "Cell",
        MovementModel::Continuous => "Continuous",
    };

    // The cadence the game is asking for, and the one it is actually holding: a
    // throttled game is slower than its chosen speed, and this is where that
    // shows.
    // The timestep already carries the throttle, so it *is* the cadence being
    // held; what was asked for is that cadence divided back out.
    let held_hz = 1.0 / fixed.timestep().as_secs_f32();
    let wanted_hz = held_hz / pacing.throttle.to_num::<f32>();

    if let Ok(mut text) = text.single_mut() {
        // Game time at the nominal cadence, so it reads the same whatever the
        // game is throttled to.
        **text = format!(
            "Tick: {} ({}) | Hz: {held_hz:.1}/{wanted_hz:.0} | Movement: {} | View: {} | Sound: {} | Layer: {}\n\
             Selected: {} | Mode: {} | Mouse: LMB {}, RMB {}\n\
             Cursor: {} | Hover: {}\n\
             {}",
            session.tick(),
            time::clock_text(time::seconds(session.tick())),
            model_str,
            if smoothing.0 { "Smoothed" } else { "Per tick" },
            if muted.0 { "Off" } else { "On" },
            hud::pretty_name(&debug.layer),
            selection_str,
            mode_str,
            mouse.pressed(MouseButton::Left) as u8,
            mouse.pressed(MouseButton::Right) as u8,
            cell_str,
            hover_str,
            ground_str,
        );
    }
}

/// Who marks a cell of the shown layer, as the occupancy fill weighs it.
#[derive(Clone, Copy)]
enum Marked {
    /// No body standing on the grid.
    Nobody,
    /// Only bodies the perspective does not make out.
    UnmadeOnly,
    /// At least one body the perspective makes out.
    MadeOut,
}

/// Draws a faint grid over the playable area, tinting the occupied cells of
/// the chosen layer that the perspective sees and outlining among them the
/// ground changes of form hold ahead (run in `Update`), when enabled. A cell
/// only a body the perspective does not make out marks or holds ahead stays
/// unmarked, as if that body were not there.
pub fn draw_grid(world: &World, mut draw: Gizmos) {
    if !world.resource::<DebugState>().grid {
        return;
    }
    let map = world.resource::<Map>();
    let (width, height) = (map.width(), map.height());
    let line = Color::srgba(0.0, 0.0, 0.0, 0.15);

    let filled: Vec<CellPos> = match world
        .resource::<ContentRegistry>()
        .layer(&world.resource::<DebugState>().layer)
    {
        Some(layer) => {
            // Who marks each cell, row-major: a cell only bodies the perspective
            // does not make out mark would pin a shimmer, or show a body in the
            // fog stepping into sight.
            let index = |cell: CellPos| (cell.y * width + cell.x) as usize;
            let mut marked = vec![Marked::Nobody; (width * height) as usize];
            for (_, entity) in world.resource::<EntityIndex>().all_entries() {
                // What the body marks where it stands, and the ground a change
                // of form under way holds ahead for it.
                let held: Vec<CellPos> = entity_def::claim_on(world, entity, layer.into())
                    .into_iter()
                    .flat_map(|mark| mark.cells())
                    .chain(reserved_on(world, entity, layer))
                    .collect();
                if held.is_empty() {
                    continue;
                }
                let made = made_out(world, entity);
                for cell in held {
                    let by = &mut marked[index(cell)];
                    *by = if made {
                        Marked::MadeOut
                    } else {
                        match *by {
                            Marked::Nobody | Marked::UnmadeOnly => Marked::UnmadeOnly,
                            Marked::MadeOut => Marked::MadeOut,
                        }
                    };
                }
            }
            let seen = perspective_sees(world);
            CellRect::new(CellPos::new(0, 0), CellSize::new(width, height))
                .cells()
                .filter(|&cell| {
                    map.navgrid().is_occupied(layer, cell)
                        && seen(&cell)
                        && match marked[index(cell)] {
                            Marked::Nobody | Marked::MadeOut => true,
                            Marked::UnmadeOnly => false,
                        }
                })
                .collect()
        }
        None => Vec::new(),
    };

    for cell in filled {
        fill_cell(&mut draw, cell.x, cell.y);
    }
    // The ground changes of form hold ahead, outlined apart from what bodies
    // stand on, for reservers the perspective makes out, where it sees.
    if let Some(layer) = world
        .resource::<ContentRegistry>()
        .layer(&world.resource::<DebugState>().layer)
    {
        let seen = perspective_sees(world);
        for (_, entity) in world.resource::<EntityIndex>().all_entries() {
            if !made_out(world, entity) {
                continue;
            }
            for cell in reserved_on(world, entity, layer).filter(|cell| seen(cell)) {
                outline_cell(&mut draw, cell);
            }
        }
    }
    let (width_px, height_px) = (
        width as f32 * render::CELL_PX,
        height as f32 * render::CELL_PX,
    );
    for x in 0..=width {
        let x_px = x as f32 * render::CELL_PX;
        draw.line_2d(Vec2::new(x_px, 0.0), Vec2::new(x_px, -height_px), line);
    }
    for y in 0..=height {
        let y_px = -(y as f32) * render::CELL_PX;
        draw.line_2d(Vec2::new(0.0, y_px), Vec2::new(width_px, y_px), line);
    }
}

/// What the debug overlay outlines of one body standing on the grid.
struct BodyOutline {
    /// Its exact shape.
    shape: Shape,
    /// How contact may displace it.
    bearing: Bearing,
    /// The cells it stands on for the grid that the perspective sees.
    cells: Vec<CellPos>,
    /// The cells it claims on the claim plane that the perspective sees.
    claim: Vec<CellPos>,
}

/// Draws, while the debug overlay is on, each body's exact shape in the color
/// of its contact rank — a free or working one above the demo's default
/// precedence apart, the boss — the cells it stands on for the grid and the
/// cells it claims, under either movement model, as the engine's own readers
/// give them (run in `Update`). Bodies the perspective does not make out stay
/// undrawn, and a drawn body's cells are drawn only where it sees, like the
/// grid's occupancy fill.
pub fn draw_bodies(world: &World, mut draw: Gizmos) {
    const CELLS: Color = Color::srgba(0.35, 0.9, 1.0, 0.35);
    const CLAIM: Color = Color::srgba(1.0, 0.8, 0.2, 0.6);

    if !world.resource::<DebugState>().grid {
        return;
    }
    let outlines: Vec<BodyOutline> = {
        let seen = perspective_sees(world);
        world
            .resource::<EntityIndex>()
            .alive_entries()
            .into_iter()
            // A body the perspective does not make out is not outlined: an
            // outline at its exact place would pin a shimmer or show it in the
            // fog.
            .filter(|&(_, entity)| made_out(world, entity))
            .filter_map(|(_, entity)| {
                entity_def::body_cells(world, entity).map(|cells| BodyOutline {
                    shape: entity_def::shape(world, entity),
                    bearing: entity_def::bearing(world, entity),
                    cells: cells.into_iter().filter(|cell| seen(cell)).collect(),
                    claim: match entity_def::grid_mark(world, entity) {
                        Some(mark) => match mark.plane {
                            Plane::Claim => {
                                mark.footprint.cells().filter(|cell| seen(cell)).collect()
                            }
                            Plane::Static => Vec::new(),
                        },
                        None => Vec::new(),
                    },
                })
            })
            .collect()
    };

    for outline in outlines {
        let shape = rank_color(outline.bearing);
        match outline.shape {
            Shape::Box(bounds) => {
                let rect = render::world_rect(bounds);
                draw.rect_2d(
                    Isometry2d::from_translation(rect.center()),
                    rect.size(),
                    shape,
                );
            }
            Shape::Circle { middle, radius } => {
                draw.circle_2d(
                    render::world_point(middle).truncate(),
                    radius.to_num::<f32>() * render::CELL_PX,
                    shape,
                );
            }
        }
        for cell in outline.cells {
            draw.rect_2d(
                Isometry2d::from_translation(render::cell_point(cell).truncate()),
                Vec2::splat(render::CELL_PX * 0.8),
                CELLS,
            );
        }
        for cell in outline.claim {
            draw.rect_2d(
                Isometry2d::from_translation(render::cell_point(cell).truncate()),
                Vec2::splat(render::CELL_PX),
                CLAIM,
            );
        }
    }
}

/// The color the overlay draws a body of `bearing` in: by its contact rank,
/// a free or working one above the demo's default precedence apart.
pub fn rank_color(bearing: Bearing) -> Color {
    match bearing.rank() {
        Rank::Free | Rank::Working => match bearing {
            Bearing::Movable { precedence, .. }
                if precedence
                    > Precedence::Level(FixedU64::from_num(
                        ferrets_demo_content::DEFAULT_PRECEDENCE,
                    )) =>
            {
                ABOVE_BODY
            }
            Bearing::Movable { .. } => FREE_BODY,
            Bearing::Fixed => unreachable!("a free or working body is movable"),
        },
        Rank::Planted => PLANTED_BODY,
        Rank::Fixed => FIXED_BODY,
    }
}

/// Draws the pathfinding hierarchy while the debug overlay is on: cluster
/// borders, the entrances crossing them, and each selected unit's plan — its
/// refined cells and the corridor crossings still ahead (run in `Update`).
pub fn draw_hierarchy(
    mut gizmos: Gizmos,
    map: Res<Map>,
    debug: Res<DebugState>,
    selection: Res<Selection>,
    session: Res<GameSession>,
    units: Query<(&EntityInfoComponent, &LocationComponent, &MoveComponent)>,
) {
    const CLUSTER: Color = Color::srgba(0.9, 0.7, 0.1, 0.5);
    const ENTRANCE: Color = Color::srgba(0.9, 0.7, 0.1, 0.9);
    const SEGMENT: Color = Color::srgb(0.2, 0.9, 0.9);
    const CORRIDOR: Color = Color::srgba(0.2, 0.9, 0.9, 0.5);

    if !debug.grid {
        return;
    }
    let hierarchy = map.hierarchy();
    let (w, h) = (map.width() as f32, map.height() as f32);

    // Cluster borders.
    let size = hierarchy.cluster_size();
    for x in (size..map.width()).step_by(size as usize) {
        let xp = x as f32 * render::CELL_PX;
        gizmos.line_2d(
            Vec2::new(xp, 0.0),
            Vec2::new(xp, -h * render::CELL_PX),
            CLUSTER,
        );
    }
    for y in (size..map.height()).step_by(size as usize) {
        let yp = -(y as f32) * render::CELL_PX;
        gizmos.line_2d(
            Vec2::new(0.0, yp),
            Vec2::new(w * render::CELL_PX, yp),
            CLUSTER,
        );
    }

    // Entrances of every mover shape the hierarchy serves. A wide mover has its
    // own, narrower set, so drawing all of them shows where clearance bites.
    let cell_middle = |cell: CellPos| render::cell_point(cell).truncate();
    for shape in hierarchy.shapes() {
        for transition in hierarchy.transitions(shape) {
            gizmos.line_2d(
                cell_middle(transition.a),
                cell_middle(transition.b),
                ENTRANCE,
            );
            gizmos.circle_2d(cell_middle(transition.a), render::CELL_PX * 0.15, ENTRANCE);
        }
    }

    // Each selected unit's plan: the refined segment cell by cell, then the
    // corridor crossings still ahead.
    let selected = session
        .local_player()
        .map_or(&[][..], |local| selection.get(local));
    for (info, location, movement) in &units {
        if !selected.contains(&info.id()) {
            continue;
        }
        let mut from = render::world_point(location.position).truncate();
        for cell in movement.path.iter().rev() {
            let to = cell_middle(*cell);
            gizmos.line_2d(from, to, SEGMENT);
            from = to;
        }
        for crossing in movement.corridor.iter().rev() {
            let to = cell_middle(crossing.from);
            gizmos.line_2d(from, to, CORRIDOR);
            gizmos.circle_2d(to, render::CELL_PX * 0.2, CORRIDOR);
            from = cell_middle(crossing.to);
        }
    }
}

/// Draws every unit's order queue while the debug overlay is on: a line per
/// order from the unit to its target, colored by the order's kind (run in
/// `Update`).
#[allow(clippy::too_many_arguments)]
pub fn draw_orders(
    mut gizmos: Gizmos,
    debug: Res<DebugState>,
    registry: Res<ContentRegistry>,
    map: Res<Map>,
    session: Res<GameSession>,
    fog: Res<VisibilityGrid>,
    watch: Res<render::ObserverPerspective>,
    reveal: Res<FogReveal>,
    units: Query<(
        &EntityInfoComponent,
        &LocationComponent,
        &OrderQueueComponent,
        Option<&PatrolComponent>,
        &Visibility,
        Option<&render::Sighted>,
    )>,
    targets: Query<(
        &EntityInfoComponent,
        &LocationComponent,
        &Visibility,
        Option<&render::Sighted>,
    )>,
) {
    const MOVE: Color = Color::srgb(0.3, 0.85, 0.4);
    const COMBAT: Color = Color::srgb(1.0, 0.35, 0.25);
    const GUARD: Color = Color::srgb(0.3, 0.9, 0.9);
    const HARVEST: Color = Color::srgb(0.85, 0.7, 0.2);
    const BUILD: Color = Color::srgb(0.35, 0.55, 1.0);
    // Matches the always-on work-link hue, and stays apart from MOVE's green.
    const REPAIR: Color = Color::srgb(0.9, 0.5, 0.9);

    if !debug.grid {
        return;
    }

    // A site to found is named by its anchor; its line ends at the
    // footprint's middle.
    let footprint_middle = |anchor: CellPos, size: CellSize| {
        render::world_point(map.location_at_clamped(anchor, size).middle()).truncate()
    };
    let point = |position: FixedUVec2| render::world_point(position).truncate();
    // The target end is judged as the unit is: a line to a target the
    // perspective does not make out is not drawn.
    let entity_center = |id| {
        targets
            .iter()
            .find(|(info, ..)| info.id() == id)
            .filter(|(_, _, visibility, sighted)| render::made_out(visibility, *sighted))
            .map(|(_, location, ..)| render::world_point(location.position).truncate())
    };

    // A line to a target, or none for a target the perspective does not
    // make out.
    let line = |end: Option<Vec2>, color: Color| match end {
        Some(end) => OrderLine::To { end, color },
        None => OrderLine::Unseen,
    };
    let to = |end: Vec2, color: Color| OrderLine::To { end, color };
    let end_of = |order: &Order| -> OrderLine {
        match order {
            Order::Move { goal } => match goal {
                MoveGoal::Position(target) => to(point(*target), MOVE),
                MoveGoal::Within { .. } => OrderLine::Lineless,
            },
            Order::AttackMove { target } => to(point(*target), COMBAT),
            Order::Attack { target, .. } => match target {
                AttackTarget::Entity(id) => line(entity_center(*id), COMBAT),
                AttackTarget::Cell(cell) => to(render::cell_point(*cell).truncate(), COMBAT),
            },
            Order::Guard { target } => line(entity_center(*target), GUARD),
            Order::Follow { target } => line(entity_center(*target), GUARD),
            Order::Harvest { target } => line(entity_center(*target), HARVEST),
            Order::Build { task } => match task {
                BuildTask::Found { type_name, anchor } => {
                    let size = registry
                        .entity(type_name)
                        .and_then(|def| Form::checked(def, map.movement_model()))
                        .map_or(CellSize::ONE, Form::extent);
                    to(footprint_middle(*anchor, size), BUILD)
                }
                BuildTask::Join { site } => line(entity_center(*site), BUILD),
            },
            Order::Repair { target } => line(entity_center(*target), REPAIR),
            Order::Patrol { .. } => OrderLine::Lineless,
            Order::Board { target } => line(entity_center(*target), GUARD),
            Order::Load { target } => line(entity_center(*target), GUARD),
            Order::Unload { at } => match at {
                Some(cell) => to(render::cell_point(*cell).truncate(), GUARD),
                None => OrderLine::Lineless,
            },
            Order::Cast { target, .. } => match target {
                Some(SkillTarget::Entity(id)) => line(entity_center(*id), COMBAT),
                Some(SkillTarget::Cell(cell)) => to(render::cell_point(*cell).truncate(), COMBAT),
                None => OrderLine::Lineless,
            },
            // A form change happens where the unit stands, so it has no line.
            Order::Train | Order::Research { .. } | Order::Morph { .. } | Order::Die => {
                OrderLine::Lineless
            }
        }
    };
    // Whether the perspective sees every cell of `rect`.
    let sees_all = |rect: CellRect| {
        reveal.reveals()
            || rect
                .cells()
                .all(|cell| render::sees(&session, &watch, &fog, cell.x, cell.y))
    };

    for (_, location, queue, patrol, visibility, sighted) in &units {
        // Don't reveal the orders of a unit the fog hides or the perspective
        // only glimpses.
        if !render::made_out(visibility, sighted) {
            continue;
        }
        let start = render::world_point(location.position).truncate();
        for (index, entry) in queue.0.iter().enumerate() {
            match &entry.order {
                Order::Move {
                    goal: MoveGoal::Within { rect, range },
                } => {
                    // A walk within a range closes on what the order after it
                    // is aimed at, and is drawn in its color only where that
                    // order's line is and the perspective sees every cell it
                    // closes on.
                    let Some(OrderLine::To { color, .. }) =
                        queue.0.get(index + 1).map(|parent| end_of(&parent.order))
                    else {
                        continue;
                    };
                    if !sees_all(*rect) {
                        continue;
                    }
                    // The cells the walk closes on, the reach its range
                    // grants around them, and a line to their nearest
                    // point — where the walker heads.
                    let bounds = rect.bounds();
                    let low = render::world_point(bounds.min()).truncate();
                    let high = render::world_point(bounds.max()).truncate();
                    let middle = (low + high) / 2.0;
                    let size = (high - low).abs();
                    gizmos.rect_2d(Isometry2d::from_translation(middle), size, color);
                    if *range > 0 {
                        let reach = *range as f32 * render::CELL_PX;
                        let grown = size + Vec2::splat(2.0 * reach);
                        let corner = match map.projection() {
                            Projection::Isometric => 0.0,
                            Projection::Orthogonal => reach,
                        };
                        gizmos
                            .rounded_rect_2d(Isometry2d::from_translation(middle), grown, color)
                            .corner_radius(corner);
                    }
                    let nearest = start.clamp(low.min(high), low.max(high));
                    gizmos.line_2d(start, nearest, color);
                }
                Order::Patrol { target } => {
                    // Both patrol endpoints; before the order starts, the
                    // return point is where the unit stands.
                    let end = point(*target);
                    let home = point(patrol.map_or(location.position, |p| p.home));
                    gizmos.line_2d(home, end, COMBAT);
                    gizmos.circle_2d(end, render::CELL_PX * 0.25, COMBAT);
                    gizmos.circle_2d(home, render::CELL_PX * 0.25, COMBAT);
                }
                order @ (Order::Move {
                    goal: MoveGoal::Position(_),
                }
                | Order::AttackMove { .. }
                | Order::Attack { .. }
                | Order::Guard { .. }
                | Order::Follow { .. }
                | Order::Harvest { .. }
                | Order::Build { .. }
                | Order::Repair { .. }
                | Order::Board { .. }
                | Order::Load { .. }
                | Order::Unload { .. }
                | Order::Cast { .. }
                | Order::Train
                | Order::Research { .. }
                | Order::Morph { .. }
                | Order::Die) => {
                    match end_of(order) {
                        OrderLine::To { end, color } => {
                            gizmos.line_2d(start, end, color);
                            gizmos.circle_2d(end, render::CELL_PX * 0.25, color);
                        }
                        // A vanished target leaves nothing to point at.
                        OrderLine::Lineless | OrderLine::Unseen => {}
                    }
                }
            }
        }
    }
}

/// Where an order's debug line goes.
enum OrderLine {
    /// The order draws no line to a target.
    Lineless,
    /// The order's target is one the perspective does not make out.
    Unseen,
    /// A line to `end`, in `color`.
    To {
        /// Where the line ends.
        end: Vec2,
        /// The order kind's color.
        color: Color,
    },
}

/// The cells the change of form under way on `entity` holds ahead on `layer`,
/// on either plane.
fn reserved_on(world: &World, entity: Entity, layer: LayerId) -> impl Iterator<Item = CellPos> {
    entity_def::reservation(world, entity)
        .into_iter()
        .flat_map(|reservation| reservation.marks().collect::<Vec<_>>())
        .filter(move |mark| mark.layers & LayerMask::from(layer) != LayerMask::EMPTY)
        .flat_map(|mark| mark.footprint.cells())
}

/// Outlines `cell` in the color of ground held ahead.
fn outline_cell(gizmos: &mut Gizmos, cell: CellPos) {
    const RESERVED: Color = Color::srgba(1.0, 0.65, 0.0, 0.9);
    let left = cell.x as f32 * render::CELL_PX;
    let top = -(cell.y as f32) * render::CELL_PX;
    gizmos.rect_2d(
        Isometry2d::from_translation(Vec2::new(
            left + render::CELL_PX / 2.0,
            top - render::CELL_PX / 2.0,
        )),
        Vec2::splat(render::CELL_PX - 2.0),
        RESERVED,
    );
}

/// Tints a single cell red by stacking translucent lines (gizmos have no fill).
fn fill_cell(gizmos: &mut Gizmos, x: u32, y: u32) {
    const STEP_PX: f32 = 4.0;
    let fill = Color::srgba(1.0, 0.2, 0.2, 0.35);
    let left = x as f32 * render::CELL_PX;
    let right = left + render::CELL_PX;
    let top = -(y as f32) * render::CELL_PX;

    let mut offset = STEP_PX / 2.0;
    while offset < render::CELL_PX {
        let yp = top - offset;
        gizmos.line_2d(Vec2::new(left, yp), Vec2::new(right, yp), fill);
        offset += STEP_PX;
    }
}

/// What the map's ground is at `cell`: its terrain, and each layer's level
/// there and the slope it is part of.
fn ground_text(map: &Map, registry: &ContentRegistry, cell: CellPos) -> String {
    let grid = map.navgrid();
    let Some(terrain) = grid.terrain(cell) else {
        return "Terrain: Off the map".to_string();
    };
    let terrain = registry
        .terrains()
        .find(|&(_, id)| id == terrain)
        .map_or("?", |(name, _)| name);
    let layers: Vec<String> = registry
        .layers()
        .filter_map(|(name, layer)| {
            let relief = grid.relief(layer, cell)?;
            let slope = match relief.slope {
                Some(Slope::Ramp(rises)) => {
                    format!("ramp rising {}", format!("{rises:?}").to_lowercase())
                }
                Some(Slope::Cliff(rises)) => {
                    format!("cliff rising {}", format!("{rises:?}").to_lowercase())
                }
                None => "flat".to_string(),
            };
            Some(format!(
                "{}: Level {}, {}",
                hud::pretty_name(name),
                relief.level,
                hud::capitalized(&slope)
            ))
        })
        .collect();
    format!(
        "Terrain: {} | {}",
        hud::pretty_name(terrain),
        layers.join(" | ")
    )
}

/// The grid cell under the cursor, if the cursor is over the playable area.
fn cursor_cell(
    windows: &Query<&Window, With<PrimaryWindow>>,
    cameras: &Query<(&Camera, &GlobalTransform), With<Camera2d>>,
) -> Option<(u32, u32)> {
    let world = cursor_world(windows, cameras)?;
    let (x, y) = (world.x / render::CELL_PX, -world.y / render::CELL_PX);
    (x >= 0.0 && y >= 0.0).then_some((x as u32, y as u32))
}

/// The world position under the cursor, if the cursor is in the window.
fn cursor_world(
    windows: &Query<&Window, With<PrimaryWindow>>,
    cameras: &Query<(&Camera, &GlobalTransform), With<Camera2d>>,
) -> Option<Vec2> {
    let (window, (camera, camera_transform)) = (windows.single().ok()?, cameras.single().ok()?);
    let cursor = window.cursor_position()?;
    camera.viewport_to_world_2d(camera_transform, cursor).ok()
}

/// Whether the perspective makes `entity` out, as its sprite is shown: never
/// one off the map, whose sprite is hidden.
fn made_out(world: &World, entity: Entity) -> bool {
    world.get::<Visibility>(entity).is_some_and(|visibility| {
        render::made_out(visibility, world.get::<render::Sighted>(entity))
    })
}

/// The perspective's test of whether it sees a cell: everywhere under the fog
/// reveal, else where its fog shows the cell.
fn perspective_sees(world: &World) -> impl Fn(&CellPos) -> bool + '_ {
    let reveals = world.resource::<FogReveal>().reveals();
    let (session, watch, fog) = (
        world.resource::<GameSession>(),
        world.resource::<render::ObserverPerspective>(),
        world.resource::<VisibilityGrid>(),
    );
    move |cell| reveals || render::sees(session, watch, fog, cell.x, cell.y)
}
