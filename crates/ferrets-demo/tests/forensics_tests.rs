//! Scratch replay-forensics harness, run by hand against a recorded game:
//! rebuilds the skirmish from the replay header, replays it headless, and
//! reports movers that sat still while still under way, sprites that faced
//! somewhere other than the step they took, and walks whose step swung from one
//! tick to the next.
//!
//! Run with: `FREP=replays/<stamp>.frep cargo test -p ferrets-demo --test
//! forensics_tests -- --ignored --nocapture`
//!
//! `CONCEAL=<type substring>` prints every tick the concealment marker of a
//! matching entity flips, with the veil coverage under every cell of its
//! footprint and the fold the simulation makes of it, within the
//! `FOCUS_FROM`/`FOCUS_TO` range. `FIELD_MAP=<field>,<tick>` prints that
//! field's coverage as a map at that tick, with every source of it marked.
//! `PASSIVES=<type substring>` prints every tick the set of buffs a matching
//! entity bears changes, with its pools, within the same range.
//! `FOCUS=<id>` dumps that entity's state per tick within the range, with
//! its owner's stockpile.
//! `AREA=<x>,<y>,<width>,<height>` prints, every tick within the same range,
//! each body whose footprint, covered cells or grid mark meets that cell
//! rectangle, with its position, those three rects and its front order.
//! `COMMANDS=<substring>` prints every recorded command whose text holds the
//! substring, with the tick and the player it came from.
//! `REFRESH_TIMES=1` times every hierarchy refresh the game runs — on a copy,
//! after each tick that left the hierarchy dirty — and prints each with its
//! tick, then the count, total, mean and longest.
//! `SELECTION=<player>` prints, at each tick that player's recorded commands
//! hold a command other than a selection change and five ticks later, every
//! entity in that player's selection with its type, stance and position.
//! `CREEP=1` prints every body with no order that moves on thirty ticks
//! running: the tick range of the creep and how far it went.
//! `VISIBILITY_TIMES=1` times every tick and, after it, the fog of war
//! recompute run again on the tick's end state into a scratch grid — the
//! game's own grid is set aside and put back untouched — and prints the
//! count, total, mean and longest of each, with the recompute's share of the
//! tick.

mod utils;

use std::{
    collections::BTreeMap,
    fs::File,
    io::BufReader,
    time::{Duration, Instant},
};

use bevy::prelude::*;

use ferrets_bevy::{
    content::{pool_def::PoolId, registry::ContentRegistry},
    geometry::{cell_pos::CellPos, cell_rect::CellRect, cell_size::CellSize},
    math::{
        FixedI64,
        facing::{self, Facing},
        fixed_uvec2::FixedUVec2,
        fixed_vec2::FixedVec2,
    },
    recording::playback::ReplayPlayback,
    replay::replay::Replay,
    simulation::{
        components::{
            concealed::ConcealedComponent, entity_buffs::BuffsComponent,
            entity_info::EntityInfoComponent, hidden::HiddenComponent, location::LocationComponent,
            movement::MoveComponent, order_queue::OrderQueueComponent, owner::OwnerComponent,
            pools::PoolsComponent, resource::ResourceCarrierComponent, stance::StanceComponent,
        },
        entity_def,
        entity_index::EntityIndex,
        fields::{self, FieldGrid},
        game_loop::visibility,
        map::Map,
        resources::PlayerResources,
        selection::Selection,
        session::{GameSession, player_id::PlayerId},
        simulation_id::SimulationId,
        visibility::VisibilityGrid,
    },
    tick,
};
use ferrets_demo::restage;

/// One sampled tick of one entity's life.
struct Sample {
    tick: u32,
    position: FixedUVec2,
    queued: usize,
    front: Option<String>,
    /// Whether the entity was under way — carrying the movement state a walk
    /// runs on. An order that stands still by design, building or working a
    /// seam, drops it, which is what tells the two apart.
    under_way: bool,
    /// The slot the entity answers to, so a report can be read per player.
    owner: Option<PlayerId>,
    /// The look direction written this tick, to hold against the step actually
    /// taken: a sprite points along this, so the two parting company is a unit
    /// facing one way and walking another.
    facing: Facing,
}

#[test]
#[ignore = "manual forensics harness; set FREP to a .frep path"]
fn replay_forensics() {
    let path = std::env::var("FREP").expect("set FREP to a .frep path");
    let replay = Replay::read(BufReader::new(File::open(&path).expect("replay opens")))
        .expect("replay reads");
    // Every recorded command as text, with its tick and player.
    let replay_inputs: Vec<(u32, PlayerId, String)> = (0..=replay.last_tick().unwrap_or(0))
        .flat_map(|tick| {
            replay
                .inputs_at(tick)
                .iter()
                .flat_map(move |(player, commands)| {
                    commands
                        .iter()
                        .map(move |command| (tick, *player, format!("{command:?}")))
                })
                .collect::<Vec<_>>()
        })
        .collect();
    if let Ok(wanted) = std::env::var("COMMANDS") {
        for (tick, player, text) in &replay_inputs {
            if text.contains(wanted.as_str()) {
                println!("command t{tick} p{player} {text}");
            }
        }
    }
    let mut rebuilt = restage::rebuild(replay).expect("the replay's game rebuilds");
    let last = rebuilt.last_tick.expect("the recording holds ticks");
    let app = &mut rebuilt.app;
    println!(
        "replay {path}: {last} ticks, {:?} movement",
        app.world().resource::<Map>().movement_model()
    );

    // FOCUS=<simulation id> dumps that entity's full movement state per tick;
    // FOCUS_FROM/FOCUS_TO bound the dump's tick range.
    let focus: Option<u32> = std::env::var("FOCUS").ok().and_then(|id| id.parse().ok());
    let focus_from: u32 = std::env::var("FOCUS_FROM")
        .ok()
        .and_then(|tick| tick.parse().ok())
        .unwrap_or(0);
    let focus_to: u32 = std::env::var("FOCUS_TO")
        .ok()
        .and_then(|tick| tick.parse().ok())
        .unwrap_or(u32::MAX);

    let conceal: Option<String> = std::env::var("CONCEAL").ok();
    let field_map: Option<(String, u32)> = std::env::var("FIELD_MAP").ok().and_then(|spec| {
        let (name, tick) = spec.split_once(',')?;
        Some((name.to_string(), tick.parse().ok()?))
    });
    let mut was_concealed: BTreeMap<SimulationId, bool> = BTreeMap::new();
    let passives: Option<String> = std::env::var("PASSIVES").ok();
    let area: Option<CellRect> = std::env::var("AREA").ok().map(|spec| {
        let numbers: Vec<u32> = spec
            .split(',')
            .map(|number| number.parse().expect("AREA holds whole numbers"))
            .collect();
        let [x, y, width, height] = numbers[..] else {
            panic!("AREA is <x>,<y>,<width>,<height>");
        };
        CellRect::new(CellPos::new(x, y), CellSize::new(width, height))
    });
    let mut refreshes: Option<Vec<(u32, Duration)>> =
        std::env::var("REFRESH_TIMES").ok().map(|_| Vec::new());
    let mut visibility_times: Option<(Vec<Duration>, Vec<Duration>)> =
        std::env::var("VISIBILITY_TIMES")
            .ok()
            .map(|_| (Vec::new(), Vec::new()));
    let mut bore: BTreeMap<SimulationId, Vec<String>> = BTreeMap::new();

    // SELECTION=<player>: the ticks that player gave a command, and five after.
    let selection_ticks: Option<(PlayerId, Vec<u32>)> = std::env::var("SELECTION")
        .ok()
        .and_then(|player| player.parse().ok())
        .map(|player: PlayerId| {
            let ticks = (0..=last)
                .filter(|&tick| {
                    replay_inputs.iter().any(|(at, from, text)| {
                        *at == tick && *from == player && !text.starts_with("Select")
                    })
                })
                .flat_map(|tick| [tick, tick + 5])
                .collect();
            (player, ticks)
        });
    let mut tracks: BTreeMap<SimulationId, (String, Vec<Sample>)> = BTreeMap::new();
    for _ in 0..last + 10 {
        let tick_started = Instant::now();
        tick::run_tick(app.world_mut());
        let tick_took = tick_started.elapsed();
        if let Some((ticks, recomputes)) = &mut visibility_times {
            let world = app.world_mut();
            let kept = world
                .remove_resource::<VisibilityGrid>()
                .expect("a game in progress has a fog grid");
            let players = world.resource::<GameSession>().slots().len();
            world.insert_resource(VisibilityGrid::new(players, kept.width(), kept.height()));
            let started = Instant::now();
            visibility::recompute_visibility(world);
            recomputes.push(started.elapsed());
            world.insert_resource(kept);
            ticks.push(tick_took);
        }
        let world = app.world_mut();
        let tick = world.resource::<GameSession>().tick();
        if let Some((player, ticks)) = &selection_ticks
            && ticks.contains(&tick)
        {
            let selected: Vec<String> = world
                .resource::<Selection>()
                .get(*player)
                .iter()
                .filter_map(|&id| {
                    world
                        .resource::<EntityIndex>()
                        .alive(id)
                        .map(|entity| (id, entity))
                })
                .map(|(id, entity)| {
                    let entity_ref = world.entity(entity);
                    let name = entity_ref
                        .get::<EntityInfoComponent>()
                        .map_or("?", |info| info.type_name());
                    let stance = entity_ref
                        .get::<StanceComponent>()
                        .map(|StanceComponent(stance)| *stance);
                    let position = entity_ref
                        .get::<LocationComponent>()
                        .map(|location| location.position);
                    format!("{id:?} {name} {stance:?} at {position:?}")
                })
                .collect();
            println!("t{tick} selection of {player}: {}", selected.join(", "));
        }
        if let Some(refreshes) = &mut refreshes {
            let map = world.resource::<Map>();
            if map.hierarchy().is_dirty() {
                let mut hierarchy = map.hierarchy().clone();
                let started = Instant::now();
                hierarchy.refresh(map.nav_grid());
                let took = started.elapsed();
                println!("t{tick} refresh {took:?}");
                refreshes.push((tick, took));
            }
        }
        if let Some(wanted) = &conceal
            && (focus_from..=focus_to).contains(&tick)
        {
            let registry = world.resource::<ContentRegistry>();
            let veil = registry.field("veil");
            for (id, entity) in world.resource::<EntityIndex>().alive_entries() {
                let entity_ref = world.entity(entity);
                let Some(info) = entity_ref.get::<EntityInfoComponent>() else {
                    continue;
                };
                if !info.type_name().contains(wanted.as_str()) {
                    continue;
                }
                let concealed = entity_ref.contains::<ConcealedComponent>();
                let before = was_concealed.insert(id, concealed);
                if before == Some(concealed) {
                    continue;
                }
                let location = entity_ref.get::<LocationComponent>();
                let anchor = location.map(|_| entity_def::location(world, entity).anchor());
                // The veil over every cell the body occupies, and the fold the
                // simulation makes of them by the type's own coverage rule: a
                // covered anchor beside a marker that just went is a wide body
                // part way out of the veil.
                let def = registry.def(info.type_id());
                let covered = match (veil, location) {
                    (Some(veil), Some(_)) => {
                        let grid = world.resource::<FieldGrid>();
                        let cells: Vec<String> = entity_def::location(world, entity)
                            .footprint()
                            .cells()
                            .map(|cell| {
                                format!("({},{}) {:?}", cell.x, cell.y, grid.covered(veil, cell))
                            })
                            .collect();
                        format!(
                            "fold {} cells [{}]",
                            fields::concealed_of(world, def, entity),
                            cells.join(" ")
                        )
                    }
                    _ => "n/a".to_string(),
                };
                let hidden = entity_ref.contains::<HiddenComponent>();
                let front = entity_ref
                    .get::<OrderQueueComponent>()
                    .and_then(|queue| queue.0.front().map(|entry| format!("{:?}", entry.order)));
                println!(
                    "t{tick} {id:?} {} concealed {concealed} (was {before:?}) pos {:?} anchor {anchor:?} veil {covered} hidden {hidden} front {front:?}",
                    info.type_name(),
                    location.map(|location| location.position),
                );
            }
        }
        if let Some(area) = area
            && (focus_from..=focus_to).contains(&tick)
        {
            for (id, entity) in world.resource::<EntityIndex>().alive_entries() {
                let entity_ref = world.entity(entity);
                let (Some(info), Some(location)) = (
                    entity_ref.get::<EntityInfoComponent>(),
                    entity_ref.get::<LocationComponent>(),
                ) else {
                    continue;
                };
                let footprint = entity_def::location(world, entity).footprint();
                let bounds = if entity_def::of(world, entity).can_move() {
                    entity_def::shape(world, entity).cell_bounds()
                } else {
                    footprint
                };
                // A seated body stands off the grid and marks nothing there.
                let mark = entity_def::stands_on_grid(world, entity)
                    .then(|| entity_def::grid_mark(world, entity))
                    .flatten();
                if !footprint.intersects(area)
                    && !bounds.intersects(area)
                    && !mark.is_some_and(|mark| mark.footprint.intersects(area))
                {
                    continue;
                }
                let front = entity_ref
                    .get::<OrderQueueComponent>()
                    .and_then(|queue| queue.0.front().map(|entry| format!("{:?}", entry.order)));
                println!(
                    "t{tick} AREA {id:?} {} pos ({}, {}) footprint {footprint:?} bounds {bounds:?} mark {mark:?} front {front:?}",
                    info.type_name(),
                    location.position.x,
                    location.position.y,
                );
            }
        }
        if let Some(wanted) = &passives
            && (focus_from..=focus_to).contains(&tick)
        {
            let registry = world.resource::<ContentRegistry>();
            for (id, entity) in world.resource::<EntityIndex>().alive_entries() {
                let entity_ref = world.entity(entity);
                let Some(info) = entity_ref.get::<EntityInfoComponent>() else {
                    continue;
                };
                if !info.type_name().contains(wanted.as_str()) {
                    continue;
                }
                let names: Vec<String> =
                    entity_ref
                        .get::<BuffsComponent>()
                        .map_or_else(Vec::new, |buffs| {
                            buffs
                                .active()
                                .map(|(buff, _)| {
                                    registry.entity_buff_name(buff).unwrap_or("?").to_string()
                                })
                                .collect()
                        });
                let before = bore.insert(id, names.clone());
                if before.as_ref() == Some(&names) {
                    continue;
                }
                let pools = entity_ref
                    .get::<PoolsComponent>()
                    .expect("a simulation entity carries a pool store");
                let health = pools.current(PoolId::HEALTH);
                let energy = pools.current(PoolId::ENERGY);
                println!(
                    "t{tick} {id:?} {} bears {names:?} (was {before:?}) health {health:?} energy {energy:?}",
                    info.type_name(),
                );
            }
        }
        if let Some(focus) = focus
            && (focus_from..=focus_to).contains(&tick)
            && let Some(entity) = world.resource::<EntityIndex>().alive(SimulationId(focus))
        {
            let entity_ref = world.entity(entity);
            let position = entity_ref
                .get::<LocationComponent>()
                .map(|location| location.position);
            let facing = entity_ref
                .get::<LocationComponent>()
                .map(|location| location.facing);
            let carried = entity_ref
                .get::<ResourceCarrierComponent>()
                .map(|carrier| format!("{:?} x{}", carrier.kind, carrier.amount));
            let form = entity_ref
                .get::<EntityInfoComponent>()
                .map(|info| info.type_name().to_string());
            let hidden = entity_ref.get::<HiddenComponent>().is_some();
            let front = entity_ref
                .get::<OrderQueueComponent>()
                .and_then(|queue| queue.0.front().map(|entry| format!("{:?}", entry.order)));
            let movement = entity_ref
                .get::<MoveComponent>()
                .map(|movement| {
                    format!(
                        "path {:?} corridor {} plan {:?} frustration {} wait {} best {:?} pursued {:?} avoid {} detoured {}",
                        movement.path,
                        movement.corridor.len(),
                        movement.plan,
                        movement.frustration,
                        movement.wait_ticks,
                        movement.best_distance,
                        movement.pursued,
                        movement.avoid_claims,
                        movement.detoured,
                    )
                });
            let owner = entity_ref
                .get::<OwnerComponent>()
                .map(|owner| owner.player());
            let stock: Vec<String> = world
                .resource::<PlayerResources>()
                .iter()
                .filter(|(player, _, _)| Some(*player) == owner)
                .map(|(_, kind, amount)| format!("{kind} {amount}"))
                .collect();
            println!(
                "t{tick} owner {owner:?} stock {stock:?} form {form:?} pos {position:?} facing {facing:?} carried {carried:?} hidden {hidden} front {front:?} move {movement:?}"
            );
        }
        if let Some((name, at)) = &field_map
            && tick == *at
        {
            let registry = world.resource::<ContentRegistry>();
            let field = registry.field(name).expect("the field is registered");
            let map = world.resource::<Map>();
            let grid = world.resource::<FieldGrid>();
            let mut sources: Vec<(String, CellPos)> = Vec::new();
            for (_, entity) in world.resource::<EntityIndex>().alive_entries() {
                let entity_ref = world.entity(entity);
                let Some(info) = entity_ref.get::<EntityInfoComponent>() else {
                    continue;
                };
                if !entity_ref.contains::<LocationComponent>() {
                    continue;
                }
                if registry
                    .def(info.type_id())
                    .field_sources
                    .iter()
                    .any(|source| source.field() == field)
                {
                    sources.push((
                        info.type_name().to_string(),
                        entity_def::location(world, entity).anchor(),
                    ));
                }
            }
            println!(
                "field '{name}' at t{tick}; sources {sources:?}; '#' covered, 'S' source anchor"
            );
            for y in 0..map.height() {
                let row: String = (0..map.width())
                    .map(|x| {
                        let cell = CellPos::new(x, y);
                        if sources.iter().any(|(_, anchor)| *anchor == cell) {
                            'S'
                        } else if grid.covered(field, cell).is_empty() {
                            '.'
                        } else {
                            '#'
                        }
                    })
                    .collect();
                println!("{y:3} {row}");
            }
        }
        let entries = world.resource::<EntityIndex>().alive_entries();
        for (id, entity) in entries {
            let entity_ref = world.entity(entity);
            let Some(location) = entity_ref.get::<LocationComponent>() else {
                continue;
            };
            let Some(info) = entity_ref.get::<EntityInfoComponent>() else {
                continue;
            };
            let (queued, front) =
                entity_ref
                    .get::<OrderQueueComponent>()
                    .map_or((0, None), |queue| {
                        (
                            queue.0.len(),
                            queue.0.front().map(|entry| format!("{:?}", entry.order)),
                        )
                    });
            tracks
                .entry(id)
                .or_insert_with(|| (info.type_name().to_string(), Vec::new()))
                .1
                .push(Sample {
                    tick,
                    position: location.position,
                    queued,
                    front,
                    under_way: entity_ref.get::<MoveComponent>().is_some(),
                    owner: entity_ref
                        .get::<OwnerComponent>()
                        .map(|owner| owner.player()),
                    facing: location.facing,
                });
        }
    }

    let playback = app.world().resource::<ReplayPlayback>();
    println!(
        "playback done: {}, checksum mismatch: {:?}",
        playback.is_done(),
        playback.mismatch()
    );

    if let Some(refreshes) = &refreshes {
        let total: Duration = refreshes.iter().map(|&(_, took)| took).sum();
        let longest = refreshes.iter().max_by_key(|&&(_, took)| took);
        let mean = match u32::try_from(refreshes.len()) {
            Ok(count) if count > 0 => Some(total / count),
            Ok(_) | Err(_) => None,
        };
        println!(
            "refreshes: {}, total {total:?}, mean {mean:?}, longest {longest:?}",
            refreshes.len()
        );
    }
    if let Some((ticks, recomputes)) = &visibility_times {
        let summary = |name: &str, times: &[Duration]| {
            let total: Duration = times.iter().sum();
            let longest = times.iter().max().copied().unwrap_or_default();
            let mean = total / u32::try_from(times.len().max(1)).expect("ticks fit a u32");
            println!(
                "{name}: {}, total {total:?}, mean {mean:?}, longest {longest:?}",
                times.len()
            );
            total
        };
        let tick_total = summary("ticks", ticks);
        let recompute_total = summary("visibility recomputes", recomputes);
        println!(
            "visibility share of a tick: {:.1}%",
            100.0 * recompute_total.as_secs_f64() / tick_total.as_secs_f64().max(f64::MIN_POSITIVE)
        );
    }

    // TYPE=<substring> prints every 10th sample of matching entities' tracks.
    if let Ok(wanted) = std::env::var("TYPE") {
        for (id, (name, track)) in &tracks {
            if !name.contains(&wanted) {
                continue;
            }
            let owner = track.first().and_then(|sample| sample.owner);
            println!("track {name} {id:?} owner {owner:?}:");
            for sample in track.iter().step_by(10) {
                println!(
                    "  t{} ({}, {}) queued {} front {:?}",
                    sample.tick,
                    sample.position.x,
                    sample.position.y,
                    sample.queued,
                    sample.front.as_deref().unwrap_or("none"),
                );
            }
        }
    }

    // Creep: a body with no order that moves on thirty ticks running —
    // contact settling that never ends; a shove from a passing walker lasts a
    // few ticks.
    if std::env::var("CREEP").is_ok() {
        for (id, (name, track)) in &tracks {
            let mut run: Option<(u32, u32, FixedI64)> = None;
            let report = |run: Option<(u32, u32, FixedI64)>| {
                if let Some((from, to, far)) = run
                    && to - from + 1 >= 30
                {
                    println!("CREEP {name} {id:?}: ticks {from}..{to}, {far} cells");
                }
            };
            for pair in track.windows(2) {
                let (before, after) = (&pair[0], &pair[1]);
                let creeping = after.queued == 0
                    && before.queued == 0
                    && after.tick == before.tick + 1
                    && after.position != before.position;
                if !creeping {
                    report(run.take());
                    continue;
                }
                let step = before
                    .position
                    .distance(after.position)
                    .to_num::<FixedI64>();
                run = Some(match run {
                    Some((from, _, far)) => (from, after.tick, far + step),
                    None => (after.tick, after.tick, step),
                });
            }
            report(run);
        }
    }

    // Facing flick: the look the sprite is drawn at disagrees with the step the
    // body took, so the unit walks one way while pointing another.
    for (id, (name, track)) in &tracks {
        let mut runs: Vec<(u32, u32)> = Vec::new();
        for pair in track.windows(2) {
            let (before, after) = (&pair[0], &pair[1]);
            if after.tick != before.tick + 1 || !after.under_way {
                continue;
            }
            let Some(stepped) = stepped_sector(offset(before.position, after.position)) else {
                continue;
            };
            if stepped == sector(after.facing) {
                continue;
            }
            match runs.last_mut() {
                Some(run) if run.1 + 1 == after.tick => run.1 = after.tick,
                _ => runs.push((after.tick, after.tick)),
            }
        }
        for (from, to) in runs {
            println!("FLICK {name} {id:?}: ticks {from}..{to}, looked off the step taken");
        }
    }

    // Wobble: the step itself swinging from one tick to the next, whatever the
    // facing does with it. A walk that alternates between two directions reads
    // as a unit jinking on the spot — and since a unit looks along its step,
    // its sprite swings with it.
    for (id, (name, track)) in &tracks {
        let mut runs: Vec<(u32, u32)> = Vec::new();
        for window in track.windows(3) {
            let [before, between, after] = window else {
                continue;
            };
            if after.tick != before.tick + 2 || !after.under_way {
                continue;
            }
            let Some(was) = stepped_sector(offset(before.position, between.position)) else {
                continue;
            };
            let Some(now) = stepped_sector(offset(between.position, after.position)) else {
                continue;
            };
            // Neighboring directions are the gentle turn any walk makes; two
            // apart is a swing of a right angle or more.
            if turns_apart(was, now) < 2 {
                continue;
            }
            match runs.last_mut() {
                Some(run) if run.1 + 1 >= after.tick => run.1 = after.tick,
                _ => runs.push((after.tick, after.tick)),
            }
        }
        for (from, to) in runs {
            println!("WOBBLE {name} {id:?}: ticks {from}..{to}, the step swung a right angle");
        }
    }

    // Stuck: >= 40 consecutive sampled ticks under way and < 0.05 net movement
    // from the window's start. Being under way is what makes it a fault rather
    // than a job: a builder raising a site and a worker at a seam both stand
    // still for far longer than this with an order in hand, and neither is
    // stuck.
    let threshold = utils::fixed("0.05");
    for (id, (name, track)) in &tracks {
        let mut start = 0;
        while start < track.len() {
            if track[start].queued == 0 || !track[start].under_way {
                start += 1;
                continue;
            }
            let mut end = start;
            while end + 1 < track.len()
                && track[end + 1].queued > 0
                && track[end + 1].under_way
                && track[start].position.distance(track[end + 1].position) < threshold
            {
                end += 1;
            }
            if track[end].tick.saturating_sub(track[start].tick) >= 40 {
                println!(
                    "STUCK {name} {id:?}: ticks {}..{} at ({}, {}), front order {:?}",
                    track[start].tick,
                    track[end].tick,
                    track[start].position.x,
                    track[start].position.y,
                    track[start].front.as_deref().unwrap_or("none"),
                );
            }
            start = end + 1;
        }
    }
}

/// The offset from one sampled position to the next, which unsigned positions
/// cannot hold themselves.
fn offset(from: FixedUVec2, to: FixedUVec2) -> FixedVec2 {
    FixedVec2::new(
        to.x.to_num::<FixedI64>() - from.x.to_num::<FixedI64>(),
        to.y.to_num::<FixedI64>() - from.y.to_num::<FixedI64>(),
    )
}

/// The shortest step whose direction the eye can read, in cells. Below it the
/// body is being nudged by its neighbors rather than walking, and which way it
/// looks while that happens says nothing.
const READABLE_STEP: FixedI64 = FixedI64::lit("0.05");

/// Which of the eight sprite directions a bearing falls in, numbered clockwise
/// from north.
///
/// The eight are what a viewer can tell apart, so they are also the resolution
/// worth reporting: finer than that would rank differences the screen cannot
/// show.
fn sector(facing: Facing) -> u8 {
    let eighth = facing::PER_TURN / 8;
    ((facing.to_bits() as u32 + eighth / 2) % facing::PER_TURN / eighth) as u8
}

/// The sector a step was taken along, or `None` when the step is too short to
/// point anywhere — below that the body is being nudged by its neighbors rather
/// than walking, and which way it goes while that happens says nothing.
fn stepped_sector(direction: FixedVec2) -> Option<u8> {
    if direction.x.abs() < READABLE_STEP && direction.y.abs() < READABLE_STEP {
        return None;
    }
    Facing::of(direction).map(sector)
}

/// How many sprite directions apart two looks are, the short way round the
/// eight.
fn turns_apart(one: u8, other: u8) -> u8 {
    let apart = one.abs_diff(other);
    apart.min(8 - apart)
}
