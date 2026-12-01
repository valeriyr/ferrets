//! Whether the ground takes a footprint: ground its shape may stand on, free
//! on the navigation grid, and clear of what holds the ground there without
//! claiming its cells.

use bevy_ecs::{entity::Entity, world::World};
use ferrets_content::{
    entity_type_def::EntityTypeDef, location::Solidity, registry::ContentRegistry,
    relation::Relations, skills::SummonArrival,
};
use ferrets_geometry::{
    cell_pos::CellPos, cell_rect::CellRect, cell_size::CellSize, location::Location, shape::Shape,
};
use ferrets_nav_grid::{
    cliff_crossing::CliffCrossing, layer_mask::LayerMask, mover_shape::MoverShape,
};
use ferrets_physics::{
    body::{Bearing, State},
    contact,
};

use crate::{
    entity_def,
    entity_index::EntityIndex,
    form::Form,
    grid_mark::{GridMark, Plane},
    make_way,
    map::Map,
    movement_model::MovementModel,
    session::player_id::PlayerId,
    simulation_id::SimulationId,
};

/// A body a placement puts down, as contact will meet it once it stands.
#[derive(Debug, Clone, Copy)]
pub struct Newcomer {
    /// Its body.
    form: Form,
    /// Its owner, `None` for nobody's.
    owner: Option<PlayerId>,
    /// How contact will displace it.
    bearing: Bearing,
    /// The bodies it may displace at all.
    jostles: Relations,
}

/// How a newcomer holds itself once it stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Posture {
    /// Rises, or changes form on ground it reserved: fixed.
    Fixed,
    /// Rests: idle.
    Resting,
    /// Changes form where it stands: at work.
    Working,
}

impl Posture {
    /// The posture a summoned body lands in, as its `arrival` says: at rest
    /// when it stands at once, fixed while it rises.
    pub fn arriving(arrival: SummonArrival) -> Self {
        match arrival {
            SummonArrival::Standing => Posture::Resting,
            SummonArrival::Rising => Posture::Fixed,
        }
    }
}

/// What a placement sets down.
#[derive(Debug, Clone, Copy)]
pub enum Lands<'a> {
    /// A body not yet in play, of type `def` and owned by `owner`, read as
    /// its type is authored.
    New {
        /// Its type.
        def: &'a EntityTypeDef,
        /// Its owner, `None` for nobody's.
        owner: Option<PlayerId>,
    },
    /// `entity`, already in play, as a body of `def` — its own type, or the
    /// form a change of form sets it down in — read as it is: its owner, its
    /// stance, and its live stats in its own type.
    Existing {
        /// The entity.
        entity: Entity,
        /// The type it lands as.
        def: &'a EntityTypeDef,
    },
}

impl<'a> Lands<'a> {
    /// The type it lands as.
    pub fn def(self) -> &'a EntityTypeDef {
        match self {
            Lands::New { def, .. } | Lands::Existing { def, .. } => def,
        }
    }

    /// Its owner, `None` for nobody's.
    ///
    /// Panics for an existing entity that is not a simulation entity.
    pub fn owner(self, world: &World) -> Option<PlayerId> {
        match self {
            Lands::New { owner, .. } => owner,
            Lands::Existing { entity, .. } => entity_def::owner(world, entity),
        }
    }
}

impl Newcomer {
    /// What `lands` sets down, on the game's map (see [`entity_def::form`]),
    /// in `posture` (see [`Newcomer::in_form`]).
    ///
    /// Panics if its type stands nowhere, or carries no stat its precedence
    /// or weight reads.
    pub fn new(world: &World, lands: Lands, posture: Posture) -> Self {
        Newcomer::in_form(world, lands, entity_def::form(world, lands.def()), posture)
    }

    /// What `lands` sets down in `form`, its form on the game's map already
    /// read, in `posture`: fixed while it rises, holds a reservation or never
    /// walks; else movable in that state — as its type is authored for a body
    /// not yet in play ([`entity_def::base_bearing_in`]), as the entity lands
    /// for one in play ([`entity_def::landing_bearing`]).
    ///
    /// Panics if its type carries no stat its precedence or weight reads.
    pub fn in_form(world: &World, lands: Lands, form: Form, posture: Posture) -> Self {
        let def = lands.def();
        let movable = |state| match lands {
            Lands::New { .. } => entity_def::base_bearing_in(def, state).unwrap_or(Bearing::Fixed),
            Lands::Existing { entity, .. } => {
                entity_def::landing_bearing(world, entity, def, state)
            }
        };
        let bearing = match posture {
            Posture::Fixed => Bearing::Fixed,
            Posture::Resting => movable(State::Idle),
            Posture::Working => movable(State::Working),
        };
        Newcomer {
            form,
            owner: lands.owner(world),
            bearing,
            jostles: entity_def::jostles(def),
        }
    }

    /// Its body.
    pub fn form(self) -> Form {
        self.form
    }

    /// Its owner, `None` for nobody's.
    pub fn owner(self) -> Option<PlayerId> {
        self.owner
    }

    /// How contact will displace it.
    pub fn bearing(self) -> Bearing {
        self.bearing
    }
}

/// A body standing on the map that keeps static footprints off its cells
/// though it claims none.
pub(crate) struct GroundHolder {
    /// The layers it stands on.
    layers: LayerMask,
    /// The cells it keeps static footprints off.
    footprint: CellRect,
    /// Which static footprints it keeps off them.
    keeps: Keeps,
}

/// Which static footprints a ground holder keeps off its cells.
enum Keeps {
    /// Solid ones: a mover, which no solid footprint is raised over.
    Solid,
    /// Those its solidity keeps off: a body that never walks.
    BySolidity(Solidity),
}

/// Whether the ground at `anchor` takes a footprint of `shape` on `plane`,
/// whoever stands there: every cell ground the shape may stand on, the shape
/// crossing between its own cells, and a static footprint on one level and no
/// slope where its domain's layer spans levels.
pub fn takes(map: &Map, anchor: CellPos, shape: MoverShape, plane: Plane) -> bool {
    let grid = map.nav_grid();
    let flat = match (plane, shape.cliff_crossing) {
        (Plane::Static, Some(CliffCrossing::Ramp | CliffCrossing::Cross)) => {
            grid.is_flat(anchor, shape)
        }
        (Plane::Static, None)
        | (Plane::Claim, Some(CliffCrossing::Ramp | CliffCrossing::Cross) | None) => true,
    };
    grid.fits_ground(anchor, shape) && grid.holds_together(anchor, shape) && flat
}

/// Whether the ground takes `newcomer` standing `at` on the plane its form
/// marks: ground it [`takes`]; every cell free of standing footprints but for
/// what `lifted` marks — what the bodies being placed mark on it already (see
/// [`entity_def::grid_mark`]) — and, for a body claiming its cells, clear of
/// units and reservations but those of `lifted`'s holders, none lying over it
/// as a placement of `newcomer` measures it ([`lies_over`]); and no ground
/// holder keeping it off but `ignored`, those bodies themselves.
///
/// Panics if `at` is the place of a body of another size than `newcomer`'s.
pub fn can_place(
    world: &World,
    at: Location,
    newcomer: Newcomer,
    lifted: &[GridMark],
    ignored: &[Entity],
) -> bool {
    on_free_ground(world, at, newcomer, lifted)
        && match newcomer.form.plane() {
            Plane::Claim => true,
            Plane::Static => is_clear(&ground_holders(world, ignored), at.anchor(), newcomer.form),
        }
}

/// [`can_place`] with the ground holders already read: `holders`, from
/// [`ground_holders`], read only for a footprint on the static plane.
pub(crate) fn can_place_clear_of(
    world: &World,
    at: Location,
    newcomer: Newcomer,
    lifted: &[GridMark],
    holders: &[GroundHolder],
) -> bool {
    on_free_ground(world, at, newcomer, lifted)
        && match newcomer.form.plane() {
            Plane::Claim => true,
            Plane::Static => is_clear(holders, at.anchor(), newcomer.form),
        }
}

/// Every ground holder standing now, alive or dying, remains included, none
/// of `ignored` counted and none whose death has ended.
pub(crate) fn ground_holders(world: &World, ignored: &[Entity]) -> Vec<GroundHolder> {
    world
        .resource::<EntityIndex>()
        .all_entries()
        .into_iter()
        .filter_map(|(_, entity)| {
            // An entity off the map holds no ground and stands nowhere; one
            // seated in a berth sits on its job's ground and leaves it only
            // through a set-down; one whose death has ended leaves its ground
            // to what it leaves behind.
            if ignored.contains(&entity)
                || entity_def::hidden(world, entity)
                || entity_def::attached(world, entity)
                || entity_def::died(world, entity)
            {
                return None;
            }
            let standing_def = entity_def::of(world, entity);
            let standing_location = standing_def
                .location
                .expect("a body standing on the grid has a location");
            // What claims its cells is judged in `clear_of_units`; a body on
            // the claim plane claiming none keeps solid static footprints off
            // every cell its body lies over; a static body keeps off what its
            // solidity says.
            let (footprint, keeps) = match (standing_location.solidity(), Plane::of(standing_def)) {
                (Solidity::Solid, Plane::Static | Plane::Claim) => return None,
                (Solidity::Underfoot | Solidity::Passable, Plane::Claim) => {
                    (entity_def::shape(world, entity).cell_bounds(), Keeps::Solid)
                }
                (solidity @ (Solidity::Underfoot | Solidity::Passable), Plane::Static) => (
                    entity_def::location(world, entity).footprint(),
                    Keeps::BySolidity(solidity),
                ),
            };
            Some(GroundHolder {
                layers: standing_location.occupies(),
                footprint,
                keeps,
            })
        })
        .collect()
}

/// Whether `body`, standing on the grid, lies over `newcomer` standing `at`
/// as a placement measures it: on the static plane by the whole cells its
/// true shape's bounds lie over ([`entity_def::measured_rect`]); on the claim
/// plane by its claim where contact would part the two as the placement may
/// (see [`parts`]), else by its true shape ([`entity_def::shape`]) against
/// the newcomer's.
///
/// Panics as [`entity_def::measured_rect`] does.
pub(crate) fn lies_over(world: &World, body: Entity, newcomer: Newcomer, at: Location) -> bool {
    let placing = Placing::new(world.resource::<Map>(), newcomer, at);
    placing.body_lies_over(world, body, || parts(world, placing.model, body, newcomer))
}

/// Whether contact parts a body and a newcomer lying over each other as the
/// placement may.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Parting {
    /// Contact moves the newcomer off the body, or the body off the newcomer
    /// where the placement may clear it.
    Parts,
    /// Neither gives way — contact halves the overlap of two bodies at rest,
    /// or moves neither of two fixed bodies — or contact would move a body
    /// the placement may not clear.
    Stays,
}

/// Whether contact would part `body`, standing on the grid, from `newcomer`
/// lying over it as the placement may under `model`: on the continuous
/// model, when the newcomer alone gives way to the body, or the body gives
/// way to the newcomer ([`contact::gives_way`] asked both ways) and the
/// placement may clear it ([`make_way::clears`]); never on the cell model,
/// where contact parts no bodies.
///
/// Panics if `body` is not a simulation entity standing on the map.
pub fn parts(world: &World, model: MovementModel, body: Entity, newcomer: Newcomer) -> Parting {
    match model {
        MovementModel::Cell => return Parting::Stays,
        MovementModel::Continuous => {}
    }
    let bearing = entity_def::bearing(world, body);
    let meeting = entity_def::meeting_with(world, body, newcomer.owner, newcomer.jostles);
    let body_gives_way = contact::gives_way(bearing, newcomer.bearing, meeting);
    let newcomer_gives_way = contact::gives_way(newcomer.bearing, bearing, meeting.mirrored());
    if body_gives_way {
        if make_way::clears(world, body, newcomer.owner) {
            Parting::Parts
        } else {
            Parting::Stays
        }
    } else if newcomer_gives_way {
        Parting::Parts
    } else {
        Parting::Stays
    }
}

/// A newcomer at the place a placement judges, and what every body there is
/// measured against.
#[derive(Debug, Clone, Copy)]
struct Placing {
    /// The body placed.
    newcomer: Newcomer,
    /// The cells it takes.
    footprint: CellRect,
    /// Its true shape there.
    placed: Shape,
    /// The game's movement model.
    model: MovementModel,
}

impl Placing {
    /// `newcomer` standing `at` on `map`.
    fn new(map: &Map, newcomer: Newcomer, at: Location) -> Self {
        let model = map.movement_model();
        Placing {
            newcomer,
            footprint: at.footprint(),
            placed: newcomer.form.shape_at(model, at),
            model,
        }
    }

    /// Whether `body` lies over the newcomer as [`lies_over`] measures it,
    /// `parting` how contact would part the two.
    fn body_lies_over(
        self,
        world: &World,
        body: Entity,
        parting: impl FnOnce() -> Parting,
    ) -> bool {
        let plane = self.newcomer.form.plane();
        let claimed = entity_def::measured_rect(world, body, plane).intersects(self.footprint);
        match plane {
            Plane::Static => claimed,
            Plane::Claim => self.shape_lies_over(entity_def::shape(world, body), claimed, parting),
        }
    }

    /// Whether a body of the claim plane standing as `shape` lies over the
    /// newcomer: by its claim, `claimed` where it meets the footprint, where
    /// `parting` says contact parts the two as the placement may, else by
    /// `shape` — against a circle where the two overlap, against a box where
    /// the whole cells its bounds lie over meet the footprint.
    fn shape_lies_over(
        self,
        shape: Shape,
        claimed: bool,
        parting: impl FnOnce() -> Parting,
    ) -> bool {
        // The cells first: a body whose claim and shape both miss the
        // newcomer's cells lies over nothing, whether the two part or not.
        let bounds = shape.cell_bounds();
        if !claimed && !bounds.intersects(self.footprint.union(self.placed.cell_bounds())) {
            return false;
        }
        match parting() {
            Parting::Parts => claimed,
            Parting::Stays => match self.placed {
                Shape::Circle { .. } => shape.overlaps(self.placed),
                Shape::Box(_) => bounds.intersects(self.footprint),
            },
        }
    }
}

/// Whether the ground [`takes`] `newcomer` standing `at` on the plane its
/// form marks, every cell free of standing footprints but for what `lifted`
/// marks, and clear of reservations and, for a body claiming its cells, of
/// units (see [`clear_of_units`]).
///
/// Panics if `at` is the place of a body of another size than `newcomer`'s.
fn on_free_ground(world: &World, at: Location, newcomer: Newcomer, lifted: &[GridMark]) -> bool {
    let to = newcomer.form;
    assert_eq!(
        at.size(),
        to.extent(),
        "a newcomer is placed at a place of its own size"
    );
    let anchor = at.anchor();
    let map = world.resource::<Map>();
    let shape = entity_def::mover_shape(world.resource::<ContentRegistry>(), to);
    let sharing = match to.solidity() {
        Solidity::Solid => Sharing::Nobody,
        Solidity::Underfoot | Solidity::Passable => Sharing::Units,
    };
    takes(map, anchor, shape, to.plane())
        && map.is_statically_free_over_lifted(anchor, shape, lifted)
        && clear_of_units(world, at, shape.layers, newcomer, sharing, lifted)
}

/// Whom a placement shares the cells it takes with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sharing {
    /// Nobody: a body claiming its cells keeps units off them.
    Nobody,
    /// The units standing there: a body claiming no cells lies under them.
    Units,
}

/// Whether no reservation holds a cell of the footprint of `newcomer`
/// standing `at` on any of `layers` and, unless the placement shares its cells
/// with units, no unit stands over it there, but those of the holders of
/// `lifted`'s claims, each measured as a placement measures it (see
/// [`lies_over`]).
///
/// The units are the holders of the claims over the footprint and the
/// newcomer's true shape, and the ring of cells around them.
fn clear_of_units(
    world: &World,
    at: Location,
    layers: LayerMask,
    newcomer: Newcomer,
    sharing: Sharing,
    lifted: &[GridMark],
) -> bool {
    let map = world.resource::<Map>();
    let index = world.resource::<EntityIndex>();
    let grid = map.nav_grid();
    let placing = Placing::new(map, newcomer, at);
    let measured = placing.footprint.union(placing.placed.cell_bounds());
    let around = CellRect::new(
        CellPos::new(
            measured.origin.x.saturating_sub(1),
            measured.origin.y.saturating_sub(1),
        ),
        CellSize::new(measured.size.width + 2, measured.size.height + 2),
    );
    let mut holders: Vec<u32> = around
        .cells()
        .flat_map(|cell| {
            layers
                .layers()
                .flat_map(move |layer| grid.claim_holders(layer, cell).iter().copied())
        })
        .collect();
    holders.sort_unstable();
    holders.dedup();
    holders
        .into_iter()
        .map(SimulationId)
        .filter(|&holder| {
            !lifted.iter().any(|mark| match mark.plane {
                Plane::Claim => mark.holder == holder,
                Plane::Static => false,
            })
        })
        .all(|holder| {
            let body = index
                .any(holder)
                .expect("a claim's holder is a simulation entity");
            // How contact would part the holder from the newcomer, asked at
            // most once for its body and the ground it reserves.
            let mut parting = None;
            let mut part =
                || *parting.get_or_insert_with(|| parts(world, placing.model, body, newcomer));
            // A holder standing on the static plane claims cells only through
            // a reservation, read below.
            let def = entity_def::of(world, body);
            let lies_over = match (sharing, Plane::of(def)) {
                (Sharing::Units, Plane::Static | Plane::Claim)
                | (Sharing::Nobody, Plane::Static) => false,
                (Sharing::Nobody, Plane::Claim) => {
                    def.location
                        .expect("a claim's holder stands somewhere")
                        .occupies()
                        & layers
                        != LayerMask::EMPTY
                        && placing.body_lies_over(world, body, &mut part)
                }
            };
            // The ground it reserves is a fixed body of its own, on the
            // layers its destination occupies; its cells are read below.
            let reservation = entity_def::reservation(world, body);
            let reserved_over = match sharing {
                Sharing::Units => false,
                Sharing::Nobody => reservation.as_ref().is_some_and(|reservation| {
                    let shape = reservation.shape(placing.model);
                    reservation.form().occupies() & layers != LayerMask::EMPTY
                        && placing.shape_lies_over(shape, false, &mut part)
                }),
            };
            let reserves = reservation.is_some_and(|reservation| {
                reservation.marks().any(|mark| {
                    mark.layers & layers != LayerMask::EMPTY
                        && mark.footprint.intersects(placing.footprint)
                })
            });
            !lies_over && !reserved_over && !reserves
        })
}

/// Whether none of `holders` keeps a static footprint of `to` anchored at
/// `anchor` off the ground it would be raised over.
fn is_clear(holders: &[GroundHolder], anchor: CellPos, to: Form) -> bool {
    let footprint = to.rect_at(anchor);
    !holders.iter().any(|holder| {
        holder.layers & to.occupies() != LayerMask::EMPTY
            && holder.footprint.intersects(footprint)
            && match holder.keeps {
                Keeps::Solid => match to.solidity() {
                    Solidity::Solid => true,
                    Solidity::Underfoot | Solidity::Passable => false,
                },
                Keeps::BySolidity(solidity) => solidity.keeps_off(to.solidity()),
            }
    })
}
