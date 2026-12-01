//! Ground a body holds ahead of standing on it.

use bevy_ecs::{entity::Entity, world::World};
use ferrets_geometry::{location::Location, shape::Shape};
use ferrets_nav_grid::layer_mask::LayerMask;

use crate::{
    entity_def,
    form::Form,
    grid_mark::{GridMark, Plane},
    map::Map,
    movement_model::MovementModel,
    simulation_id::SimulationId,
};

/// Ground held for a body ahead of its standing on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reservation {
    /// The body the ground is held for: the holder of its claims.
    holder: SimulationId,
    /// The holder's own mark when the ground was reserved: where it lies on
    /// the same plane, the footprint is held around its cells.
    standing: Option<GridMark>,
    /// Where the body the ground is held for will stand.
    location: Location,
    /// The form that body will stand in there.
    form: Form,
}

impl Reservation {
    /// The holder's own mark when the ground was reserved.
    pub(crate) fn standing(&self) -> Option<GridMark> {
        self.standing
    }

    /// Where the body the ground is held for will stand.
    pub fn location(&self) -> Location {
        self.location
    }

    /// The form the body the ground is held for will stand in.
    pub fn form(&self) -> Form {
        self.form
    }

    /// The shape the body the ground is held for will stand as under
    /// `model` ([`Form::shape_at`]).
    pub fn shape(&self, model: MovementModel) -> Shape {
        self.form.shape_at(model, self.location)
    }

    /// The marks the reservation holds on its plane: the footprint on every
    /// layer the holder's standing mark on that plane leaves free, and the
    /// footprint less that mark's cells on the layers it holds.
    pub fn marks(&self) -> impl Iterator<Item = GridMark> {
        let holder = self.holder;
        let footprint = self.location.footprint();
        let held = self.form.occupies();
        let plane = self.form.plane();
        let cut = match self.standing {
            Some(mark) => match (mark.plane, plane) {
                (Plane::Claim, Plane::Claim) | (Plane::Static, Plane::Static) => {
                    Some((mark.footprint, mark.layers & held))
                }
                (Plane::Claim, Plane::Static) | (Plane::Static, Plane::Claim) => None,
            },
            None => None,
        };
        let shared = cut.map_or(LayerMask::EMPTY, |(_, shared)| shared);
        let around = cut.into_iter().flat_map(move |(standing, shared)| {
            footprint.minus(standing).map(move |rect| (rect, shared))
        });
        std::iter::once((footprint, held & !shared))
            .chain(around)
            .filter(|&(_, layers)| layers != LayerMask::EMPTY)
            .map(move |(footprint, layers)| GridMark {
                holder,
                footprint,
                layers,
                plane,
            })
    }
}

/// Holds for `entity` the cells a body of `form` standing at `landed` covers,
/// on the layers it occupies and the plane it stands on, around the cells
/// its own standing mark on that plane already holds.
///
/// Expects its static cells held by nothing and, under the cell model, its
/// claimed cells claimed by no one; panics in debug builds otherwise.
pub(crate) fn reserve(
    world: &mut World,
    entity: Entity,
    form: Form,
    landed: Location,
) -> Reservation {
    let reservation = Reservation {
        holder: entity_def::simulation_id(world, entity),
        standing: entity_def::grid_mark(world, entity),
        location: landed,
        form,
    };
    let mut map = world.resource_mut::<Map>();
    let model = map.movement_model();
    debug_assert!(
        reservation
            .marks()
            .all(|mark| mark.footprint.cells().all(|cell| {
                let grid = map.nav_grid();
                match (mark.plane, model) {
                    (Plane::Claim, MovementModel::Cell) => !grid.is_claimed(mark.layers, cell),
                    (Plane::Claim, MovementModel::Continuous) => true,
                    (Plane::Static, MovementModel::Cell | MovementModel::Continuous) => {
                        !grid.is_statically_occupied(mark.layers, cell)
                    }
                }
            })),
        "a reservation holds only static cells nothing holds and, under the cell model, claimed \
         cells no one claims, the reserver's own standing mark cut out"
    );
    for mark in reservation.marks() {
        map.claim(mark);
    }
    reservation
}

/// Lets go of the ground `reservation` holds: the marks it took, wherever
/// its holder has gone since.
pub(crate) fn release(world: &mut World, reservation: &Reservation) {
    let mut map = world.resource_mut::<Map>();
    for mark in reservation.marks() {
        map.unclaim(mark);
    }
}
