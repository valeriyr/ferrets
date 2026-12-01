//! The debug-build check that the navigation grid's claim plane matches the
//! bodies on it, and that those bodies stand where the grid can read them.

use std::collections::BTreeMap;

use bevy_ecs::{entity::Entity, world::World};
use ferrets_geometry::cell_pos::CellPos;
use ferrets_nav_grid::{layer_id::LayerId, layer_mask::LayerMask, nav_grid::NavGrid};

use crate::{
    components::{
        entity_info::EntityInfoComponent, hidden::HiddenComponent, location::LocationComponent,
        morph::MorphComponent, movement::MoveComponent,
    },
    entity_def,
    entity_index::EntityIndex,
    grid_mark::{GridMark, Plane},
    map::Map,
    movement_model::{self, MovementModel},
    simulation_id::SimulationId,
};

/// Asserts, in debug builds, that every entity has a location exactly when it
/// is not hidden, that every body standing on the grid keeps to the cell
/// lattice where its model asks it to, that the claim plane holds exactly the
/// claims of the bodies standing on the grid and the reservations of changes
/// under way, each under its holder, that a body holding a reservation marks
/// what it marked when it reserved, and under the cell model at most one
/// claim per cell and layer.
pub fn check(world: &mut World) {
    debug_assert!(
        locations_pair_with_hiding(world),
        "an entity has a location exactly when it is not hidden"
    );
    debug_assert!(
        bodies_keep_to_lattice(world),
        "a body standing on the grid keeps to the cell lattice but for a crossing, \
         under the cell model and for a body that cannot move"
    );
    debug_assert!(
        claims_match_bodies(world),
        "the claim plane holds exactly the claims of the bodies standing on the grid \
         and the reservations of changes under way, each under its holder"
    );
    debug_assert!(
        reservers_stay_put(world),
        "a body holding a reservation marks what it marked when it reserved"
    );
    debug_assert!(
        match world.resource::<Map>().movement_model() {
            MovementModel::Cell => claims_at_most_one(world.resource::<Map>().nav_grid()),
            MovementModel::Continuous => true,
        },
        "a cell holds one claim per layer under the cell model"
    );
}

/// Whether every body holding a reservation marks the grid as it did when it
/// reserved.
fn reservers_stay_put(world: &mut World) -> bool {
    // A raw query is fine here: every reserver is judged on its own.
    let reservers: Vec<(Entity, Option<GridMark>)> = world
        .query::<(Entity, &MorphComponent)>()
        .iter(world)
        .filter_map(|(entity, morph)| {
            morph
                .as_under_way()
                .and_then(|under_way| under_way.reservation.as_ref())
                .map(|reservation| (entity, reservation.standing()))
        })
        .collect();
    reservers
        .into_iter()
        .all(|(entity, standing)| entity_def::grid_mark(world, entity) == standing)
}

/// Whether every entity carries exactly one of a location and the hidden
/// marker.
fn locations_pair_with_hiding(world: &World) -> bool {
    world
        .resource::<EntityIndex>()
        .all_entries()
        .into_iter()
        .all(|(_, entity)| {
            let entity_ref = world.entity(entity);
            entity_ref.contains::<LocationComponent>() != entity_ref.contains::<HiddenComponent>()
        })
}

/// Whether every body standing on the grid that the lattice holds — under the
/// cell model every one, under the continuous model one on the static plane — is
/// lined up on its cells, or under the cell model on the crossing from the
/// anchor its walk left toward the one it steps to. A body whose dying phase
/// has ended is let off: it may stand unseated at its seat until it is
/// removed.
fn bodies_keep_to_lattice(world: &World) -> bool {
    let map = world.resource::<Map>();
    world
        .resource::<EntityIndex>()
        .all_entries()
        .into_iter()
        .filter(|&(_, entity)| {
            entity_def::stands_on_grid(world, entity) && !entity_def::died(world, entity)
        })
        .all(|(_, entity)| {
            let standing = entity_def::location(world, entity);
            let model = map.movement_model();
            if !movement_model::on_lattice(model, Plane::of(entity_def::of(world, entity))) {
                return true;
            }
            !standing.is_mid_crossing()
                || match model {
                    MovementModel::Cell => {
                        world
                            .entity(entity)
                            .get::<MoveComponent>()
                            .is_some_and(|movement| {
                                movement.path.last().is_some_and(|&to| {
                                    movement_model::lies_on_crossing(
                                        standing.middle(),
                                        map.location_at(movement.moving_from, standing.size())
                                            .middle(),
                                        map.location_at(to, standing.size()).middle(),
                                    )
                                })
                            })
                    }
                    MovementModel::Continuous => false,
                }
        })
}

/// Whether every cell holds on every layer exactly the claims the bodies
/// standing on the grid mark there, dying ones included, and the reservations
/// of changes under way, each under its own holder.
fn claims_match_bodies(world: &mut World) -> bool {
    let mut expected: BTreeMap<(LayerId, CellPos), Vec<u32>> = BTreeMap::new();
    let mut hold = |holder: SimulationId, layers: LayerMask, cell: CellPos| {
        for layer in layers.layers() {
            expected.entry((layer, cell)).or_default().push(holder.0);
        }
    };
    for (_, entity) in world.resource::<EntityIndex>().all_entries() {
        // As in `bodies_keep_to_lattice`: a body whose dying phase has ended
        // may stand unseated at its seat until it is removed.
        if !entity_def::stands_on_grid(world, entity) || entity_def::died(world, entity) {
            continue;
        }
        let Some(mark) = entity_def::grid_mark(world, entity) else {
            continue;
        };
        match mark.plane {
            Plane::Claim => {
                for cell in mark.footprint.cells() {
                    hold(mark.holder, mark.layers, cell);
                }
            }
            Plane::Static => {}
        }
    }
    // A raw query is fine here: each holder list is sorted below, whatever
    // order filled it.
    for (info, morph) in world
        .query::<(&EntityInfoComponent, &MorphComponent)>()
        .iter(world)
    {
        if let Some(reservation) = morph
            .as_under_way()
            .and_then(|under_way| under_way.reservation.as_ref())
        {
            for mark in reservation.marks() {
                match mark.plane {
                    Plane::Claim => {
                        for cell in mark.footprint.cells() {
                            hold(info.id(), mark.layers, cell);
                        }
                    }
                    Plane::Static => {}
                }
            }
        }
    }
    for holders in expected.values_mut() {
        holders.sort_unstable();
    }
    // Each expected list is on the grid, and the grid holds no claim beyond
    // them: its holders add up to theirs.
    let grid = world.resource::<Map>().nav_grid();
    let held: usize = holder_counts(grid).sum();
    expected
        .iter()
        .all(|(&(layer, cell), holders)| grid.claim_holders(layer, cell) == holders.as_slice())
        && held == expected.values().map(Vec::len).sum::<usize>()
}

/// Whether no cell holds more than one claim on any layer.
fn claims_at_most_one(grid: &NavGrid) -> bool {
    holder_counts(grid).all(|count| count <= 1)
}

/// How many holders claim each cell on each registered layer.
fn holder_counts(grid: &NavGrid) -> impl Iterator<Item = usize> + '_ {
    grid.layers().layers().flat_map(move |layer| {
        (0..grid.height()).flat_map(move |y| {
            (0..grid.width()).map(move |x| grid.claim_holders(layer, CellPos::new(x, y)).len())
        })
    })
}
