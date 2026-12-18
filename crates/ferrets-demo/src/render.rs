//! Renders simulation entities as placeholder colored shapes: triangles for
//! combat units, circles for workers, and squares for buildings and resources.
//!
//! Render components are attached directly to the simulation entities, so they
//! despawn automatically with them. Positions are interpolated between the
//! previous and current tick against the fixed-step overstep, so motion is
//! smooth and stays locked to the simulation cadence (it can never outrun it).
//! Unit shapes rotate to point in their facing direction.

use std::collections::{BTreeSet, HashMap, HashSet};

use bevy::{color::Luminance, prelude::*, sprite_render::AlphaMode2d};

use ferrets_bevy::{
    content::{
        detection::Detection,
        entity_stats::EntityStatId,
        entity_type_def::EntityTypeDef,
        field::FieldId,
        holder::Holder,
        location::Solidity,
        pool_def::PoolId,
        registry::ContentRegistry,
        relation::{Relation, Relations},
        resource::ResourceSourceDef,
        skills::{Casting, EntityCastEffect, SkillCaster, SkillId},
        tags,
        turret::TurretMount,
    },
    geometry::{cell_pos::CellPos, cell_rect::CellRect, cell_size::CellSize},
    math::{
        FixedU64,
        facing::{self, Facing},
        fixed_urect::FixedURect,
        fixed_uvec2::FixedUVec2,
    },
    navgrid::{
        layer_mask::LayerMask,
        slope::{Direction, Slope},
    },
    simulation::{
        command::SkillTarget,
        components::{
            annex::{AnnexComponent, Docking},
            attached::AttachedComponent,
            brood::{BredComponent, BroodComponent},
            build::{BuildComponent, BuildStage},
            cast::{CastComponent, CastStage},
            concealed::ConcealedComponent,
            dying::{DyingComponent, RemainsComponent},
            entity_buffs::BuffsComponent,
            entity_info::EntityInfoComponent,
            entity_stats::StatsComponent,
            field_source::{Emitted, FieldSourcesComponent},
            hidden::HiddenComponent,
            lifetime::LifetimeComponent,
            location::LocationComponent,
            morph::MorphComponent,
            order_queue::OrderQueueComponent,
            owner::OwnerComponent,
            pools::PoolsComponent,
            rally::{RallyPointComponent, RallyTarget},
            repair::{RepairComponent, UnderRepairComponent},
            research::ResearchComponent,
            resource::{HarvestComponent, UnderHarvestComponent},
            rise::{RiseAttendance, RisingComponent},
            tags::TagsComponent,
            train::{TrainComponent, TrainQueueComponent},
            transport::TransporterComponent,
            tunnel::TunnelEndComponent,
            turret::TurretsComponent,
        },
        entity_def,
        entity_index::EntityIndex,
        events::{EventRecord, SimulationEvent, SpawnCause},
        fields::FieldGrid,
        form::Form,
        grid_mark::Plane,
        ground::Parting,
        impacts::{Following, PendingImpacts},
        links::{self, LinkPassengers, Membership},
        map::Map,
        order::Order,
        selection::Selection,
        session::{
            GameSession, ai_detection::AiDetection, ai_vision::AiVision, local_role::LocalRole,
            player_id::PlayerId, player_mask::PlayerMask, player_slot::PlayerSlot,
        },
        simulation_id::SimulationId,
        visibility::{self, CellVisibility, Senses, Sighting, VisibilityGrid},
        watches::Watches,
    },
};
use ferrets_demo_content::maps;

use crate::{input, map, scenario::CurrentScenario, states::InGameUi};

/// The one color every projectile in flight is drawn in, so shape alone tells the
/// kinds apart.
const SHOT_COLOR: Color = Color::srgb(1.0, 0.82, 0.4);

/// The color a body's own look is traced in.
pub const LOOK_COLOR: Color = Color::srgb(1.0, 1.0, 0.4);

/// The color a gun's bearing is traced in.
///
/// A different hue from [`LOOK_COLOR`] because the two answer different questions:
/// one is where the body points, the other where the weapon is trained, and on a
/// building only the second ever moves. Warm rather than cool — the keep that
/// carries four of them sits in water, which a cool line would sink into.
pub const BEARING_COLOR: Color = Color::srgb(1.0, 0.45, 0.25);
/// What a body on the ground is drawn in: gray, and fading as it decays.
pub const REMAINS_COLOR: Color = Color::srgba(0.45, 0.44, 0.42, 1.0);

/// Screen pixels per grid cell.
pub const CELL_PX: f32 = 32.0;

/// The demo's fire, by the buff name its content declares.
pub(crate) const ON_FIRE: &str = "on_fire";

/// The health bar of a burning entity.
const FIRE_BAR_COLOR: Color = Color::srgb(1.0, 0.25, 0.1);

/// The outer edge of a tongue of flame.
const FLAME_OUTER: Color = Color::srgb(1.0, 0.45, 0.05);
/// Its brighter core.
const FLAME_INNER: Color = Color::srgb(1.0, 0.9, 0.3);

/// The interpolated render position from the previous tick.
#[derive(Component)]
pub struct PrevPos(Vec3);

impl PrevPos {
    /// The point interpolation starts from this frame.
    pub fn anchor(&self) -> Vec3 {
        self.0
    }
}

/// The look an entity held at the previous tick, the bearing interpolation
/// starts from this frame.
#[derive(Component)]
pub struct PrevFacing(Facing);

impl PrevFacing {
    /// The bearing interpolation starts from this frame.
    pub fn anchor(&self) -> Facing {
        self.0
    }
}

/// The look an entity is drawn at this frame: partway from the previous tick's
/// bearing to this one's.
///
/// Its own value rather than the sprite's rotation, because the two are not the
/// same question: everything with a facing has a drawn look, while only a
/// [`Directional`] entity turns its body to show it — a building stands square
/// however it is looking.
#[derive(Component)]
pub struct DrawnFacing(Facing);

impl DrawnFacing {
    /// The bearing the sprite is drawn looking along.
    pub fn bearing(&self) -> Facing {
        self.0
    }
}

/// Where each turret was trained at the previous tick, the bearings their own
/// interpolations start from.
#[derive(Component)]
pub struct PrevBearings(Vec<Facing>);

/// Where each turret is drawn trained this frame.
///
/// A second look, beside the body's, rather than a choice between the two: a gun
/// that comes round while its hull drives somewhere else is two directions at
/// once, and one interpolated value could only show one of them — which for a
/// turreted mover would spin the hull with the gun.
///
/// Carried only where there are guns that bear on their own, so its presence is
/// the question already answered, and one entry per gun in mounted order.
#[derive(Component)]
pub struct DrawnBearings(Vec<Facing>);

impl DrawnBearings {
    /// The bearings the guns are drawn trained along, in mounted order.
    pub fn bearings(&self) -> &[Facing] {
        &self.0
    }
}

/// Marks an entity that already has its render components attached.
#[derive(Component)]
pub struct Renderable;

/// What this node's perspective makes of a simulation entity this frame.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sighted(pub Sighting);

/// The sighting an entity is stamped with; a missing stamp is `Unseen`.
pub fn stamped(sighted: Option<&Sighted>) -> Sighting {
    match sighted {
        Some(sighted) => sighted.0,
        None => Sighting::Unseen,
    }
}

/// Whether the perspective makes an entity out in full: its sprite is drawn
/// and its stamp is `Seen`.
pub fn made_out(visibility: &Visibility, sighted: Option<&Sighted>) -> bool {
    match visibility {
        Visibility::Hidden => return false,
        Visibility::Visible | Visibility::Inherited => {}
    }
    stamped(sighted).is_seen()
}

/// Marks a renderable whose body sprite is drawn along its look rather than square
/// to the map — carried by anything that can walk, since a body's look is where it
/// is going. Buildings and resources stay axis-aligned, gun and all.
#[derive(Component)]
pub struct Directional;

/// A per-cell fog overlay sprite, darkened by the local team's visibility.
#[derive(Component)]
pub struct FogTile {
    x: u32,
    y: u32,
}

/// A per-cell field overlay sprite, tinted by what covers its cell: anyone's
/// creep, or the viewed player's own power.
#[derive(Component)]
pub struct FieldTile {
    x: u32,
    y: u32,
}

/// The outline a ghost redraws, matching the shape its building renders as (see
/// [`shape_for`]).
enum GhostShape {
    /// A rectangle spanning the footprint — square buildings.
    Rect { extent: Vec2 },
    /// A regular polygon of `sides` — the hexagon barracks and octagon fortress.
    Polygon { sides: u32, circumradius: f32 },
    /// A circle inside the footprint — the round buildings.
    Circle { circumradius: f32 },
}

/// The last-seen appearance of a scouted enemy building, kept so it can be drawn
/// as a dimmed ghost while its cell is remembered but out of sight. Render-only
/// and local to this client; persists (stale) even after the real building dies
/// in the fog, until the cell is seen again.
struct GhostSprite {
    /// The cells the remembered building was counted on.
    footprint: CellRect,
    /// The remembered building's middle, in pixels.
    center: Vec2,
    /// The cells its declared look covered.
    look: CellRect,
    /// The layers the remembered building occupied.
    layers: LayerMask,
    /// How the remembered building held the cells under it.
    solidity: Solidity,
    /// The plane the remembered building held them on.
    plane: Plane,
    /// The outline the remembered building is redrawn as.
    shape: GhostShape,
}

/// A footprint a perspective makes out or remembers that a placement ghost
/// may be refused over.
#[derive(Debug, Clone, Copy)]
pub struct MadeOutFootprint {
    /// The layers it stands on.
    pub layers: LayerMask,
    /// The cells it holds: a body's claim, or the cells it stands across when
    /// it claims none; the footprint of the body ground is reserved for.
    pub rect: CellRect,
    /// The cells its true shape lies over: for a body on the claim plane, and
    /// for reserved ground, its circle's or box's whole cells, which may reach
    /// past `rect`; `rect` itself for a footprint on the static plane.
    pub bounds: CellRect,
    /// What holds the cells.
    pub holds: Holds,
}

/// What holds a footprint a placement ghost may be refused over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Holds {
    /// A body standing there.
    Body {
        /// How it holds its cells.
        solidity: Solidity,
        /// The plane it holds them on.
        plane: Plane,
        /// Whether contact parts it from the body placed, as far as the
        /// local player may tell.
        parting: Parting,
    },
    /// Ground reserved for a change of form: a fixed body of its own,
    /// holding its cells against every newcomer.
    Reserved,
}

/// Last-seen enemy buildings, keyed by [`SimulationId`] (see [`GhostSprite`]).
#[derive(Resource, Default)]
pub struct Ghosts(HashMap<SimulationId, GhostSprite>);

impl Ghosts {
    /// The cells each remembered building's declared look covered.
    pub(crate) fn remembered(&self) -> impl Iterator<Item = CellRect> + '_ {
        self.0.values().map(|ghost| ghost.look)
    }

    /// The footprint of each remembered building.
    pub(crate) fn remembered_footprints(&self) -> impl Iterator<Item = MadeOutFootprint> + '_ {
        // Remembered by the cells it was counted on alone.
        self.0.values().map(|ghost| MadeOutFootprint {
            layers: ghost.layers,
            rect: ghost.footprint,
            bounds: ghost.footprint,
            holds: Holds::Body {
                solidity: ghost.solidity,
                plane: ghost.plane,
                parting: Parting::Stays,
            },
        })
    }
}

/// Whether the local view reveals the whole map, for inspecting the game: a
/// presentation-only toggle, under which the simulation and AI still respect
/// fog.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FogReveal {
    /// The view shows what its perspective sees.
    #[default]
    Fogged,
    /// The fog overlay clears and fogged entities draw.
    Revealed,
}

impl FogReveal {
    /// Whether the whole map shows.
    pub fn reveals(self) -> bool {
        match self {
            FogReveal::Fogged => false,
            FogReveal::Revealed => true,
        }
    }
}

/// Toggles the map-reveal view (see [`FogReveal`]) on the `V` key.
pub fn toggle_fog_reveal(keys: Res<ButtonInput<KeyCode>>, mut reveal: ResMut<FogReveal>) {
    if keys.just_pressed(KeyCode::KeyV) {
        *reveal = match *reveal {
            FogReveal::Fogged => FogReveal::Revealed,
            FogReveal::Revealed => FogReveal::Fogged,
        };
    }
}

/// The fog a watching node looks through: everything (the caster's default),
/// or one player's own view — flipping between what each player knows. Read
/// only on a node with no local player; a player's node has exactly one
/// honest perspective, its own.
#[derive(Resource, Default)]
pub struct ObserverPerspective(pub Option<PlayerId>);

/// Cycles the watching perspective on `Tab`: everything → each side's view
/// in seat order → everything. Sides, not players — vision is shared within
/// a team, so every member's view is the same view, and each side appears
/// once, represented by its first-seated member. Deliberately ungated: who
/// actually sees through the choice is enforced where it is read
/// ([`perspective`]) — on a playing node, whose fog is always its own, the
/// keypress writes a choice nothing consults.
pub fn perspective_input(
    keys: Res<ButtonInput<KeyCode>>,
    session: Res<GameSession>,
    mut watch: ResMut<ObserverPerspective>,
) {
    if !keys.just_pressed(KeyCode::Tab) {
        return;
    }
    let sides = side_representatives(&session);
    watch.0 = match watch.0 {
        None => sides.first().copied(),
        Some(current) => sides
            .iter()
            .copied()
            .skip_while(|&side| side != current)
            .nth(1),
    };
}

/// One player per side, in seat order: the first-seated member of each team,
/// and every teamless player as its own side — the sides the watching
/// perspective cycles through.
fn side_representatives(session: &GameSession) -> Vec<PlayerId> {
    let mut sides: Vec<PlayerId> = Vec::new();
    for slot in session.player_slots() {
        let seen = sides.iter().any(|&member| {
            session
                .slot(member)
                .is_some_and(|held| held.team().is_some() && held.team() == slot.team())
        });
        if !seen {
            sides.push(slot.id());
        }
    }
    sides
}

/// The knowledge this node watches the map through: the local player's own
/// team vision — or, on a node with no local player, whatever
/// [`ObserverPerspective`] holds: everything, or one chosen player's view.
/// A player, eliminated or not, only ever sees what its side sees; the
/// map-wide view and the flipping belong to the observer alone.
pub fn perspective(
    session: &GameSession,
    watch: &ObserverPerspective,
    fog: &VisibilityGrid,
    x: u32,
    y: u32,
) -> CellVisibility {
    match (session.local_player(), watch.0) {
        (Some(local), _) => fog.visibility_to(session, local, x, y),
        (None, Some(player)) => fog.visibility_to(session, player, x, y),
        (None, None) => CellVisibility::Visible,
    }
}

/// Whether this node currently sees the cell (see [`perspective`]).
pub fn sees(
    session: &GameSession,
    watch: &ObserverPerspective,
    fog: &VisibilityGrid,
    x: u32,
    y: u32,
) -> bool {
    perspective(session, watch, fog, x, y) == CellVisibility::Visible
}

/// Whether the drawing smooths what the simulation hands it — the walk between
/// two ticks' positions, and the turn between their two looks.
///
/// Cleared, every sprite sits exactly where its tick put it and looks exactly
/// where the tick says: twenty jumps a second, which is no way to play but the
/// only way to see what the simulation actually did. Presentation only, like
/// [`FogReveal`] — the sprites move differently, nothing else does.
#[derive(Resource)]
pub struct Smoothing(pub bool);

impl Default for Smoothing {
    fn default() -> Self {
        Self(true)
    }
}

/// Toggles the smoothing (see [`Smoothing`]) on the `I` key.
pub fn toggle_smoothing(keys: Res<ButtonInput<KeyCode>>, mut smoothing: ResMut<Smoothing>) {
    if keys.just_pressed(KeyCode::KeyI) {
        smoothing.0.toggle();
    }
}

/// Where the middle of `cell` is drawn.
pub(crate) fn cell_point(cell: CellPos) -> Vec3 {
    world_point(cell.middle())
}

/// Where a simulation point is drawn, in pixels (Bevy y points up, sim y
/// down).
pub(crate) fn world_point(position: FixedUVec2) -> Vec3 {
    Vec3::new(
        position.x.to_num::<f32>() * CELL_PX,
        -position.y.to_num::<f32>() * CELL_PX,
        1.0,
    )
}

/// Where a simulation rectangle is drawn, in pixels.
pub(crate) fn world_rect(bounds: FixedURect) -> Rect {
    Rect::from_corners(
        world_point(bounds.min()).truncate(),
        world_point(bounds.max()).truncate(),
    )
}

/// How far up the screen an airborne sprite is drawn from the cell it is over,
/// and how far its shadow sits below it.
const AIR_LIFT_PX: f32 = CELL_PX * 0.9;

/// Whether a type flies: its domain is in the air. Something that holds the
/// air on top of a surface — a fortress tall enough to wall the sky — is in
/// that surface's domain and casts no flight shadow.
fn airborne(registry: &ContentRegistry, def: &EntityTypeDef) -> bool {
    match (registry.layer(maps::AIR), def.location) {
        (Some(air), Some(location)) => registry.domain_def(location.domain()).layer() == air,
        _ => false,
    }
}

/// Where in the stack a type is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DrawLayer {
    /// Lifted up the screen and drawn over everything on the ground.
    Air,
    /// Drawn over what stands on the ground — a worker sitting in a tree shows
    /// on the tree, not behind it.
    Walking,
    /// Drawn where it stands, under everything that moves.
    Standing,
}

impl DrawLayer {
    /// The layer a type of `def` is drawn in.
    fn of(registry: &ContentRegistry, def: &EntityTypeDef) -> Self {
        match (airborne(registry, def), def.can_move()) {
            (true, _) => DrawLayer::Air,
            (false, true) => DrawLayer::Walking,
            (false, false) => DrawLayer::Standing,
        }
    }

    /// The draw offset of the layer.
    fn offset(self) -> Vec3 {
        match self {
            DrawLayer::Air => Vec3::new(0.0, AIR_LIFT_PX, 1.0),
            DrawLayer::Walking => Vec3::new(0.0, 0.0, 0.5),
            DrawLayer::Standing => Vec3::ZERO,
        }
    }
}

/// The draw offset for a type, by the layer it is drawn in.
///
/// Altitude is presentation only — the simulation knows nothing about it, and a
/// flier's position is the cell it is over. The lift is what makes an air unit
/// crossing water or a keep read as passing above it rather than through it.
pub(crate) fn lift(registry: &ContentRegistry, def: &EntityTypeDef) -> Vec3 {
    DrawLayer::of(registry, def).offset()
}

pub(crate) fn color_for(
    owner: Option<&OwnerComponent>,
    source: Option<&ResourceSourceDef>,
    session: &GameSession,
) -> Color {
    // Resource sources are colored by what they yield, regardless of ownership.
    if let Some(source) = source {
        return match source.kind() {
            "wood" => Color::srgb(0.45, 0.30, 0.15), // tree — brown
            "gold" => Color::srgb(0.85, 0.7, 0.2),   // gold mine — yellow
            _ => Color::srgb(0.75, 0.7, 0.4),        // other source — tan
        };
    }
    // Environment combatants share one color, whichever slot seats them.
    if owner.is_some_and(|owner| session.is_environment_slot(owner.player())) {
        return Color::srgb(0.2, 0.22, 0.26); // dark slate
    }
    match owner.map(|o| o.player()) {
        Some(player) => player_color(player),
        None => Color::srgb(0.75, 0.7, 0.4), // neutral — tan
    }
}

/// The color a player's presence is drawn in, wherever it appears — blips,
/// selection rings, vision overlays.
pub(crate) fn player_color(player: PlayerId) -> Color {
    match player {
        0 => Color::srgb(0.35, 0.55, 1.0), // blue
        1 => Color::srgb(1.0, 0.35, 0.35), // red
        2 => Color::srgb(0.4, 0.8, 0.4),   // green
        3 => Color::srgb(0.7, 0.4, 0.9),   // purple
        _ => Color::srgb(0.75, 0.7, 0.4),  // beyond the demo's seats — tan
    }
}

/// The placeholder shape used for an entity type.
enum Shape {
    /// The archer — a triangle that points where it faces.
    Triangle,
    /// Melee fighters — a diamond.
    Diamond,
    /// The raised dead — a darkened diamond wearing pale ribs across it.
    Skeleton,
    /// The swarm's spawn — a small wedge with a pale bud on its nose.
    Spawn,
    /// Siege units (those whose hits burst) — a pentagon.
    Pentagon,
    /// Workers, and the big rock — a circle.
    Circle,
    /// Larvae — a small disc with a darker core.
    Grub,
    /// Ships — a hull with a triangular bow pointing where it faces.
    Ship,
    /// Unit production — a hexagon, distinct from the main hall.
    Hexagon,
    /// The sea fortress — an octagonal wall. What sits on it is drawn from the
    /// guns it mounts, not from the shape.
    Fortress,
    /// Support units — a disc bearing a lighter cross.
    Cross,
    /// The repair drone — a small square chassis with a rotor ring at each
    /// corner and a bright welder's spark at its hub, the machine that only
    /// mends.
    RepairDrone,
    /// The gryphon pair — a beast with a saddle disc and a wing bar whose
    /// span tells the two forms apart.
    Gryphon {
        /// Whether this is the airborne form, wearing the full wingspan.
        aloft: bool,
    },
    /// The zeppelin — an envelope longer than it is wide, with a gondola
    /// slung amidships and a tail fin across the stern.
    Zeppelin,
    /// The overlord — a bloated sac wider than it is long, a lighter crown on
    /// its back and tendrils trailing beneath.
    Overlord,
    /// The hive — a dome with a lighter cap and four dark spires over its
    /// front and flanks.
    Hive,
    /// The war wagon — a hull between two wheel bars. The wheels are what make
    /// its heading readable on a body whose gun does not share it; the gun itself
    /// is drawn from its mount, like every other.
    WarWagon,
    /// The siege works — an octagon, distinct from the camp's hexagon.
    Octagon,
    /// The watch tower — a square base bearing a lighter lookout platform.
    WatchTower,
    /// Armed towers — the watch tower's silhouette with a darker four-point
    /// turret on the lookout.
    GuardTower,
    /// The spirit tower — a base bearing a pale orb in a halo, with nothing
    /// solid on the lookout at all.
    SpiritTower,
    /// The nerubian tower — a base bearing a dark body crouched on four legs.
    NerubianTower,
    /// Growths — the creep tumor and the cocoon — a disc bearing a darker core.
    Pod,
    /// The pylon — a square base bearing a lighter crystal, a diamond standing
    /// on its point.
    Pylon,
    /// The entangled mine — a mine's square bound by a ring of the owner's
    /// roots, with a darker shaft at its heart.
    EntangledMine,
    /// The comsat station — a base bearing a lighter dish.
    Dish,
    /// The tech lab — a base bearing a darker vent bar across it.
    Lab,
    /// The refinery — a base bearing a holding tank, with the shaft head at
    /// its heart and a pipe over one corner.
    Refinery,
    /// The tank — a hull with a barrel down its nose, which is what makes a
    /// gun that only fires ahead readable; planted, it wears a ring and a
    /// brace on each flank, and no barrel at all.
    Tank {
        /// Whether this is the planted form.
        sieged: bool,
    },
    /// The undead hall grown once — a keep between two dark spires under a
    /// pale lintel.
    Halls,
    /// The undead hall grown twice — a keep with dark towers at its corners
    /// and a pale keep standing at its heart.
    Citadel,
    /// Main buildings and resource sources — a square.
    Square,
    /// A burrowed swarmling — a low mound, a wide flattened disc with a darker
    /// slit across it where the body went under.
    Burrow,
    /// The wraith — a narrow dart with a swept wing bar behind its nose, the
    /// flier that fights.
    Wraith,
    /// The observer — a small disc bearing a lighter lens ring, the flier that
    /// only looks.
    Observer,
    /// The arbiter — a wide saucer with a darker rim and a pale core, the
    /// flier that veils what it flies over.
    Arbiter,
    /// The missile turret — a square pad; the rack on it is drawn from the
    /// gun it mounts, like the fortress's.
    Pad,
    /// A lowered supply depot — a darker square sunk into the ground with a
    /// lighter grate across it, walked over.
    Grate,
    /// The warren — a wide mound with three dark holes across its face.
    Warren,
    /// A burrow — a lighter rim around a dark hole going down.
    Hole,
    /// The burrower — a worm of three discs nose to tail, the head lighter,
    /// lying along where it crawls.
    Worm,
    /// A tunnel end — a square base with a dark arched mouth between two
    /// lighter posts.
    TunnelEnd,
    /// The stalker — a small body on four long legs splayed to the corners.
    Stalker,
    /// The stilt walker — an upright body high on two long legs in a wide
    /// stride, a lighter head on top.
    StiltWalker,
    /// The tusker — a broad hunched body filling its footprint, a head at
    /// the front and two pale tusks curving forward from it.
    Tusker,
    /// The burster — a swollen sac of acid in a glowing haze, three bright
    /// blisters on its back, a small head and four stubby legs.
    Burster,
    /// Brannoch, the Ford-Keeper — a hulking moss-backed warden in a halo of
    /// river light: broad shoulders of weathered stone, a horned head with
    /// two glowing eyes, moss over its back and a stone maul in its fist.
    Brannoch,
    /// A boar — a squat bristled body with a dark ridge down its back, a
    /// snout with two small tusks, pricked ears and a curl of a tail.
    Boar,
}

/// Picks a shape from the entity type name. Add new types here.
fn shape_for(type_name: &str) -> Shape {
    match type_name {
        "peasant" | "peon" | "drone" | "probe" | "wisp" | "scv" | "acolyte" => Shape::Circle,
        "grunt" | "swarmling" | "ravager" | "zealot" | "dark_templar" | "huntress" | "ghoul" => {
            Shape::Diamond
        }
        "swarmling_burrowed" => Shape::Burrow,
        "skeleton" => Shape::Skeleton,
        "hatchling" => Shape::Spawn,
        "archer" | "marine" => Shape::Triangle,
        "wraith" => Shape::Wraith,
        "mortar" => Shape::Pentagon,
        "medic" | "shaman" | "necromancer" | "binder" => Shape::Cross,
        "repair_drone" => Shape::RepairDrone,
        "observer" => Shape::Observer,
        "arbiter" => Shape::Arbiter,
        "ship" | "galley" => Shape::Ship,
        "training_camp"
        | "war_camp"
        | "spawning_pit"
        | "acid_nest"
        | "gateway"
        | "barracks"
        | "barracks_aloft"
        | "crypt"
        | "temple_of_the_damned"
        | "shipyard" => Shape::Hexagon,
        "sea_fortress" => Shape::Fortress,
        "gryphon" => Shape::Gryphon { aloft: false },
        "gryphon_aloft" => Shape::Gryphon { aloft: true },
        "zeppelin" => Shape::Zeppelin,
        "overlord" => Shape::Overlord,
        "hive" => Shape::Hive,
        "warren" => Shape::Warren,
        "burrow" => Shape::Hole,
        "burrower" => Shape::Worm,
        "tunnel" => Shape::TunnelEnd,
        "stalker" => Shape::Stalker,
        "stilt_walker" => Shape::StiltWalker,
        "tusker" => Shape::Tusker,
        "burster" => Shape::Burster,
        "brannoch" => Shape::Brannoch,
        "boar" => Shape::Boar,
        "war_wagon" => Shape::WarWagon,
        "siege_works" | "factory" | "factory_aloft" | "tusker_cavern" => Shape::Octagon,
        "watch_tower" => Shape::WatchTower,
        "guard_tower" | "photon_cannon" => Shape::GuardTower,
        "missile_turret" => Shape::Pad,
        "supply_depot_lowered" => Shape::Grate,
        "spirit_tower" => Shape::SpiritTower,
        "nerubian_tower" => Shape::NerubianTower,
        "tumor" | "cocoon" | "hive_cocoon" | "egg" => Shape::Pod,
        "larva" => Shape::Grub,
        "pylon" => Shape::Pylon,
        // The elves' ancients wear the shapes of the buildings they stand in
        // for, rooted or walking; the roots an uprooted one carries are added
        // apart from the shape (see `uprooted`).
        "ancient_of_war" | "ancient_of_war_uprooted" => Shape::Hexagon,
        "ancient_protector" | "ancient_protector_uprooted" => Shape::GuardTower,
        "entangled_mine" | "haunted_mine" => Shape::EntangledMine,
        // The terran annexes and the tank. A lifted-off structure keeps its
        // grounded shape: the lift and its shadow are what say it is flying.
        "comsat_station" => Shape::Dish,
        "tech_lab" => Shape::Lab,
        "refinery" => Shape::Refinery,
        "tank" => Shape::Tank { sieged: false },
        "siege_tank" => Shape::Tank { sieged: true },
        "big_rock" | "standing_stone" => Shape::Circle,
        // The undead hall wears its tier: the necropolis is a square like any
        // first hall, and each form it grows into has one of its own — worn
        // from the moment it starts rising, so a hall never reads as a form it
        // has left behind.
        "halls_of_the_dead" | "halls_of_the_dead_rising" => Shape::Halls,
        "black_citadel" | "black_citadel_rising" => Shape::Citadel,
        _ => Shape::Square,
    }
}

/// Whether the type is one of the elves' ancients on the move: it keeps its
/// building's shape and carries its roots along, four darker squares at the
/// corners.
fn uprooted(type_name: &str) -> bool {
    matches!(
        type_name,
        "tree_of_life_uprooted" | "ancient_of_war_uprooted" | "ancient_protector_uprooted"
    )
}

/// Attaches a placeholder shape to any simulation entity that lacks one.
///
/// The shape comes from [`shape_for`]. Anything that can walk also gets a
/// [`Directional`] marker, so its body is drawn along its look, and anything with a
/// gun of its own gets that gun's own drawn bearing beside it.
pub fn attach_sprites(
    mut commands: Commands,
    session: Res<GameSession>,
    registry: Res<ContentRegistry>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ColorMaterial>>,
    query: Query<
        (
            Entity,
            &EntityInfoComponent,
            &LocationComponent,
            Option<&OwnerComponent>,
            Option<&TurretsComponent>,
            Option<&RemainsComponent>,
        ),
        Without<Renderable>,
    >,
) {
    for (entity, info, location, owner, turret, corpse) in &query {
        let def = registry.def(info.type_id());
        let size = def.location.unwrap().size();
        let center = world_point(location.position) + lift(&registry, def);
        // Remains wear whoever fell there: the fallen type's silhouette, grayed
        // and drawn small, so a field of bodies reads as bodies rather than as
        // a crowd of whatever they were.
        let (shape, color, scale): (Shape, Color, f32) = match corpse {
            Some(corpse) => (
                shape_for(registry.def(corpse.of).name.as_str()),
                REMAINS_COLOR,
                0.6,
            ),
            None => (
                shape_for(info.type_name()),
                color_for(owner, def.resource_source.as_ref(), &session),
                1.0,
            ),
        };
        let radius = size.width.min(size.height) as f32 * CELL_PX * 0.45 * scale;

        let mut entity = commands.entity(entity);
        match shape {
            Shape::Triangle => {
                entity.insert((
                    Mesh2d(meshes.add(RegularPolygon::new(radius, 3))),
                    MeshMaterial2d(materials.add(color)),
                ));
            }
            Shape::Diamond => {
                entity.insert((
                    Mesh2d(meshes.add(RegularPolygon::new(radius, 4))),
                    MeshMaterial2d(materials.add(color)),
                ));
            }
            Shape::Pentagon => {
                entity.insert((
                    Mesh2d(meshes.add(RegularPolygon::new(radius, 5))),
                    MeshMaterial2d(materials.add(color)),
                ));
            }
            Shape::Circle => {
                entity.insert((
                    Mesh2d(meshes.add(Circle::new(radius))),
                    MeshMaterial2d(materials.add(color)),
                ));
            }
            Shape::Ship => {
                // A hull with a triangular bow whose base matches the hull's
                // width, sitting flush on the forward (+Y at rest) edge; the
                // whole silhouette rotates with the facing.
                let hull = Vec2::new(0.55, 0.65) * CELL_PX;
                // An equilateral triangle with side `s` has circumradius
                // `s/√3` and inradius `s/(2√3)` — the base offset below its
                // center.
                let circumradius = hull.x / 3f32.sqrt();
                let bow = meshes.add(RegularPolygon::new(circumradius, 3));
                let material = materials.add(color);
                entity.insert((Sprite::from_color(color, hull), Directional));
                entity.with_children(|parent| {
                    parent.spawn((
                        Mesh2d(bow),
                        MeshMaterial2d(material),
                        Transform::from_translation(Vec3::new(
                            0.0,
                            hull.y / 2.0 + circumradius / 2.0,
                            0.1,
                        )),
                    ));
                });
            }
            Shape::Hexagon => {
                entity.insert((
                    Mesh2d(meshes.add(RegularPolygon::new(radius, 6))),
                    MeshMaterial2d(materials.add(color)),
                ));
            }
            Shape::Fortress => {
                // An octagonal wall. What sits on it is drawn from its mounts.
                entity.insert((
                    Mesh2d(meshes.add(RegularPolygon::new(radius, 8))),
                    MeshMaterial2d(materials.add(color)),
                ));
            }
            Shape::Cross => {
                // A disc with a lighter cross laid over it, so a medic reads as
                // support at a glance rather than as another combat silhouette.
                let arm = Vec2::new(radius * 1.1, radius * 0.36);
                let mark = color.lighter(0.35);
                entity.insert((
                    Mesh2d(meshes.add(Circle::new(radius))),
                    MeshMaterial2d(materials.add(color)),
                ));
                entity.with_children(|parent| {
                    parent.spawn((
                        Sprite::from_color(mark, arm),
                        Transform::from_translation(Vec3::new(0.0, 0.0, 0.1)),
                    ));
                    parent.spawn((
                        Sprite::from_color(mark, Vec2::new(arm.y, arm.x)),
                        Transform::from_translation(Vec3::new(0.0, 0.0, 0.1)),
                    ));
                });
            }
            Shape::RepairDrone => {
                // A small chassis held up by four rotors, one at each corner,
                // with a welder's spark at its hub: neither a worker's disc
                // nor a medic's cross, so it reads as the machine that only
                // mends.
                let chassis = Vec2::splat(radius * 0.9);
                let rotor = meshes.add(Annulus::new(radius * 0.22, radius * 0.34));
                let rotor_color = materials.add(color.darker(0.25));
                entity.insert(Sprite::from_color(color, chassis));
                entity.with_children(|parent| {
                    for (x, y) in [(-1.0, -1.0), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)] {
                        parent.spawn((
                            Mesh2d(rotor.clone()),
                            MeshMaterial2d(rotor_color.clone()),
                            Transform::from_translation(Vec3::new(
                                x * radius * 0.62,
                                y * radius * 0.62,
                                0.1,
                            )),
                        ));
                    }
                    parent.spawn((
                        Mesh2d(meshes.add(Circle::new(radius * 0.2))),
                        MeshMaterial2d(materials.add(Color::srgb(1.0, 0.85, 0.4))),
                        Transform::from_translation(Vec3::new(0.0, 0.0, 0.2)),
                    ));
                });
            }
            Shape::Gryphon { aloft } => {
                // The beast's body points where it goes and a lighter disc
                // marks the saddle its archer fights from. The wing bar
                // across the shoulders tells the forms apart at a glance:
                // tucked short on the ground, spread to a full span aloft.
                let wingspan = if aloft { radius * 3.2 } else { radius * 1.4 };
                let wing = Vec2::new(wingspan, radius * 0.4);
                entity.insert((
                    Mesh2d(meshes.add(RegularPolygon::new(radius * 0.95, 3))),
                    MeshMaterial2d(materials.add(color)),
                ));
                entity.with_children(|parent| {
                    parent.spawn((
                        Sprite::from_color(color.lighter(0.12), wing),
                        Transform::from_translation(Vec3::new(0.0, -radius * 0.2, 0.1)),
                    ));
                    parent.spawn((
                        Mesh2d(meshes.add(Circle::new(radius * 0.3))),
                        MeshMaterial2d(materials.add(color.lighter(0.3))),
                        Transform::from_translation(Vec3::new(0.0, 0.0, 0.2)),
                    ));
                });
            }
            Shape::Zeppelin => {
                // The envelope's nose leads the facing; the darker gondola
                // hangs amidships and the fin crosses the stern.
                let gondola = Vec2::new(radius * 0.35, radius * 0.8);
                let fin = Vec2::new(radius * 0.9, radius * 0.18);
                entity.insert((
                    Mesh2d(meshes.add(Ellipse::new(radius * 0.6, radius * 1.05))),
                    MeshMaterial2d(materials.add(color)),
                ));
                entity.with_children(|parent| {
                    parent.spawn((
                        Sprite::from_color(color.darker(0.12), gondola),
                        Transform::from_translation(Vec3::new(0.0, -radius * 0.1, 0.1)),
                    ));
                    parent.spawn((
                        Sprite::from_color(color.darker(0.12), fin),
                        Transform::from_translation(Vec3::new(0.0, -radius * 0.95, 0.1)),
                    ));
                });
            }
            Shape::Overlord => {
                // The sac leads with its broad side; the crown sits high on
                // the back and three tendrils hang off the rear.
                let tendril = Vec2::new(radius * 0.12, radius * 0.7);
                entity.insert((
                    Mesh2d(meshes.add(Ellipse::new(radius * 0.95, radius * 0.7))),
                    MeshMaterial2d(materials.add(color)),
                ));
                entity.with_children(|parent| {
                    parent.spawn((
                        Mesh2d(meshes.add(Ellipse::new(radius * 0.45, radius * 0.3))),
                        MeshMaterial2d(materials.add(color.lighter(0.25))),
                        Transform::from_translation(Vec3::new(0.0, radius * 0.15, 0.1)),
                    ));
                    for lane in [-0.5, 0.0, 0.5] {
                        parent.spawn((
                            Sprite::from_color(color.darker(0.2), tendril),
                            Transform::from_translation(Vec3::new(
                                radius * lane,
                                -radius * 0.85,
                                -0.1,
                            )),
                        ));
                    }
                });
            }
            Shape::Hive => {
                // The dome fills the footprint, the cap sits high on it and
                // the spires lean out over the front and the flanks.
                let spire = Vec2::new(radius * 0.16, radius * 0.5);
                entity.insert((
                    Mesh2d(meshes.add(Ellipse::new(radius * 0.95, radius * 0.8))),
                    MeshMaterial2d(materials.add(color)),
                ));
                entity.with_children(|parent| {
                    parent.spawn((
                        Mesh2d(meshes.add(Ellipse::new(radius * 0.5, radius * 0.35))),
                        MeshMaterial2d(materials.add(color.lighter(0.2))),
                        Transform::from_translation(Vec3::new(0.0, radius * 0.15, 0.1)),
                    ));
                    for (lane, lift) in [(-0.6, 0.25), (-0.22, 0.55), (0.22, 0.55), (0.6, 0.25)] {
                        parent.spawn((
                            Sprite::from_color(color.darker(0.3), spire),
                            Transform::from_translation(Vec3::new(
                                radius * lane,
                                radius * lift,
                                0.2,
                            )),
                        ));
                    }
                });
            }
            Shape::WarWagon => {
                // A hull longer than it is wide, with wheels down each flank —
                // what makes the heading readable on a body whose gun does not
                // share it. The gun itself is drawn from its mount.
                let hull = Vec2::new(radius * 1.05, radius * 1.45);
                let wheel = Vec2::new(radius * 0.26, radius * 1.55);
                entity.insert(Sprite::from_color(color, hull));
                entity.with_children(|parent| {
                    for flank in [-1.0, 1.0] {
                        parent.spawn((
                            Sprite::from_color(color.darker(0.3), wheel),
                            Transform::from_translation(Vec3::new(flank * radius * 0.62, 0.0, 0.1)),
                        ));
                    }
                });
            }
            Shape::Octagon => {
                entity.insert((
                    Mesh2d(meshes.add(RegularPolygon::new(radius, 8))),
                    MeshMaterial2d(materials.add(color)),
                ));
            }
            Shape::WatchTower => {
                // A square base bearing a lighter round lookout — the height
                // that makes it answerable to anti-air, unarmed until upgraded.
                let px = Vec2::new(size.width as f32, size.height as f32) * CELL_PX * 0.85;
                entity.insert(Sprite::from_color(color, px));
                entity.with_children(|parent| {
                    parent.spawn((
                        Mesh2d(meshes.add(Circle::new(radius * 0.55))),
                        MeshMaterial2d(materials.add(color.lighter(0.18))),
                        Transform::from_translation(Vec3::new(0.0, 0.0, 0.1)),
                    ));
                });
            }
            Shape::GuardTower => {
                // The watch tower's silhouette with a darker four-point turret
                // mounted on the lookout — the visible difference the upgrade
                // buys.
                let px = Vec2::new(size.width as f32, size.height as f32) * CELL_PX * 0.85;
                entity.insert(Sprite::from_color(color, px));
                entity.with_children(|parent| {
                    parent.spawn((
                        Mesh2d(meshes.add(Circle::new(radius * 0.55))),
                        MeshMaterial2d(materials.add(color.lighter(0.18))),
                        Transform::from_translation(Vec3::new(0.0, 0.0, 0.1)),
                    ));
                    parent.spawn((
                        Mesh2d(meshes.add(RegularPolygon::new(radius * 0.42, 4))),
                        MeshMaterial2d(materials.add(color.darker(0.1))),
                        Transform::from_translation(Vec3::new(0.0, 0.0, 0.2)),
                    ));
                });
            }
            Shape::Spawn => {
                // A wedge two thirds of a swarmling, tipped with a pale bud:
                // plainly less than the thing it was too young to become.
                entity.insert((
                    Mesh2d(meshes.add(RegularPolygon::new(radius * 0.7, 3))),
                    MeshMaterial2d(materials.add(color)),
                ));
                entity.with_children(|parent| {
                    parent.spawn((
                        Mesh2d(meshes.add(Circle::new(radius * 0.18))),
                        MeshMaterial2d(materials.add(color.lighter(0.4))),
                        Transform::from_translation(Vec3::new(0.0, radius * 0.3, 0.1)),
                    ));
                });
            }
            Shape::Halls => {
                // A keep between two spires with a pale lintel across their
                // heads: the hall that has grown once.
                let px = Vec2::new(size.width as f32, size.height as f32) * CELL_PX * 0.85;
                let spire = Vec2::new(radius * 0.22, radius * 1.1);
                entity.insert(Sprite::from_color(color, px));
                entity.with_children(|parent| {
                    for side in [-0.62, 0.62] {
                        parent.spawn((
                            Sprite::from_color(color.darker(0.3), spire),
                            Transform::from_translation(Vec3::new(radius * side, 0.0, 0.1)),
                        ));
                    }
                    parent.spawn((
                        Sprite::from_color(
                            color.lighter(0.3),
                            Vec2::new(radius * 1.55, radius * 0.2),
                        ),
                        Transform::from_translation(Vec3::new(0.0, radius * 0.5, 0.2)),
                    ));
                });
            }
            Shape::Citadel => {
                // Towers at the corners about a keep standing on its point:
                // the hall grown all the way, and the one that shoots.
                let px = Vec2::new(size.width as f32, size.height as f32) * CELL_PX * 0.85;
                let tower = Vec2::splat(radius * 0.38);
                entity.insert(Sprite::from_color(color, px));
                entity.with_children(|parent| {
                    for corner in [(-0.62, -0.62), (-0.62, 0.62), (0.62, -0.62), (0.62, 0.62)] {
                        parent.spawn((
                            Sprite::from_color(color.darker(0.35), tower),
                            Transform::from_translation(Vec3::new(
                                radius * corner.0,
                                radius * corner.1,
                                0.1,
                            )),
                        ));
                    }
                    parent.spawn((
                        Mesh2d(meshes.add(RegularPolygon::new(radius * 0.5, 4))),
                        MeshMaterial2d(materials.add(color.lighter(0.3))),
                        Transform::from_translation(Vec3::new(0.0, 0.0, 0.2)),
                    ));
                });
            }
            Shape::Skeleton => {
                // The diamond every melee fighter wears, darkened and ribbed:
                // what walked back up off the field reads as bone at a glance.
                let bone = color.lighter(0.45);
                entity.insert((
                    Mesh2d(meshes.add(RegularPolygon::new(radius, 4))),
                    MeshMaterial2d(materials.add(color.darker(0.2))),
                ));
                entity.with_children(|parent| {
                    for (lane, span) in [(0.32, 0.5), (0.0, 0.85), (-0.32, 0.5)] {
                        parent.spawn((
                            Sprite::from_color(bone, Vec2::new(radius * span, radius * 0.14)),
                            Transform::from_translation(Vec3::new(0.0, radius * lane, 0.1)),
                        ));
                    }
                });
            }
            Shape::SpiritTower => {
                // The tower's base under an orb in a halo: what shoots is a
                // spirit, so nothing sits on the lookout.
                let px = Vec2::new(size.width as f32, size.height as f32) * CELL_PX * 0.85;
                entity.insert(Sprite::from_color(color, px));
                entity.with_children(|parent| {
                    parent.spawn((
                        Mesh2d(meshes.add(Circle::new(radius * 0.62))),
                        MeshMaterial2d(materials.add(color.lighter(0.2))),
                        Transform::from_translation(Vec3::new(0.0, 0.0, 0.1)),
                    ));
                    parent.spawn((
                        Mesh2d(meshes.add(Circle::new(radius * 0.32))),
                        MeshMaterial2d(materials.add(color.lighter(0.55))),
                        Transform::from_translation(Vec3::new(0.0, 0.0, 0.2)),
                    ));
                });
            }
            Shape::NerubianTower => {
                // The base under a dark body on four legs: the heavier gun,
                // and flat — nothing of it points up.
                let px = Vec2::new(size.width as f32, size.height as f32) * CELL_PX * 0.85;
                let leg = Vec2::new(radius * 0.16, radius * 1.35);
                entity.insert(Sprite::from_color(color, px));
                entity.with_children(|parent| {
                    for quarter in 0..4 {
                        let angle = std::f32::consts::FRAC_PI_4
                            + quarter as f32 * std::f32::consts::FRAC_PI_2;
                        parent.spawn((
                            Sprite::from_color(color.darker(0.25), leg),
                            Transform::from_translation(Vec3::new(0.0, 0.0, 0.1))
                                .with_rotation(Quat::from_rotation_z(angle)),
                        ));
                    }
                    parent.spawn((
                        Mesh2d(meshes.add(Circle::new(radius * 0.42))),
                        MeshMaterial2d(materials.add(color.darker(0.4))),
                        Transform::from_translation(Vec3::new(0.0, 0.0, 0.2)),
                    ));
                });
            }
            Shape::Grub => {
                // A small disc with a darker core: a crawler at a building's
                // foot, half the size of a worker.
                entity.insert((
                    Mesh2d(meshes.add(Circle::new(radius * 0.5))),
                    MeshMaterial2d(materials.add(color)),
                ));
                entity.with_children(|parent| {
                    parent.spawn((
                        Mesh2d(meshes.add(Circle::new(radius * 0.2))),
                        MeshMaterial2d(materials.add(color.darker(0.15))),
                        Transform::from_translation(Vec3::new(0.0, 0.0, 0.1)),
                    ));
                });
            }
            Shape::Pod => {
                // A disc with a darker core: a growth on the ground rather than
                // a structure standing on it.
                entity.insert((
                    Mesh2d(meshes.add(Circle::new(radius))),
                    MeshMaterial2d(materials.add(color)),
                ));
                entity.with_children(|parent| {
                    parent.spawn((
                        Mesh2d(meshes.add(Circle::new(radius * 0.45))),
                        MeshMaterial2d(materials.add(color.darker(0.15))),
                        Transform::from_translation(Vec3::new(0.0, 0.0, 0.1)),
                    ));
                });
            }
            Shape::Pylon => {
                // A square base with a lighter crystal standing on its point,
                // taller than it is wide.
                let px = Vec2::new(size.width as f32, size.height as f32) * CELL_PX * 0.85;
                entity.insert(Sprite::from_color(color, px));
                entity.with_children(|parent| {
                    parent.spawn((
                        Mesh2d(meshes.add(Rhombus::new(radius * 0.7, radius * 1.4))),
                        MeshMaterial2d(materials.add(color.lighter(0.25))),
                        Transform::from_translation(Vec3::new(0.0, 0.0, 0.1)),
                    ));
                });
            }
            Shape::EntangledMine => {
                // A mine, in a mine's color, bound by a ring of the owner's
                // roots round its middle — nothing like the corner roots a
                // walking ancient carries — with a darker shaft at its heart.
                let px = Vec2::new(size.width as f32, size.height as f32) * CELL_PX * 0.85;
                let grip = owner.map_or(color.darker(0.2), |owner| player_color(owner.player()));
                entity.insert(Sprite::from_color(color, px));
                entity.with_children(|parent| {
                    parent.spawn((
                        Mesh2d(meshes.add(Annulus::new(radius * 0.62, radius * 0.8))),
                        MeshMaterial2d(materials.add(grip)),
                        Transform::from_translation(Vec3::new(0.0, 0.0, 0.1)),
                    ));
                    parent.spawn((
                        Mesh2d(meshes.add(Circle::new(radius * 0.3))),
                        MeshMaterial2d(materials.add(color.darker(0.3))),
                        Transform::from_translation(Vec3::new(0.0, 0.0, 0.1)),
                    ));
                });
            }
            Shape::Dish => {
                // A base with a lighter dish on it, and the mast fixed at
                // its top: the station has no speed, so it is drawn square to
                // the map and nothing about it may assert a heading.
                let px = Vec2::new(size.width as f32, size.height as f32) * CELL_PX * 0.85;
                entity.insert(Sprite::from_color(color, px));
                entity.with_children(|parent| {
                    parent.spawn((
                        Mesh2d(meshes.add(Circle::new(radius * 0.5))),
                        MeshMaterial2d(materials.add(color.lighter(0.3))),
                        Transform::from_translation(Vec3::new(0.0, 0.0, 0.1)),
                    ));
                    parent.spawn((
                        Sprite::from_color(color.darker(0.25), Vec2::new(radius * 0.16, radius)),
                        Transform::from_translation(Vec3::new(0.0, radius * 0.45, 0.2)),
                    ));
                });
            }
            Shape::Refinery => {
                // A holding tank on the base, with the shaft head at its
                // heart in the same darker ring an entangled mine wears: the
                // seam is still down there, and the gold comes up through
                // this.
                let px = Vec2::new(size.width as f32, size.height as f32) * CELL_PX * 0.85;
                let pipe = owner.map_or(color.darker(0.25), |owner| player_color(owner.player()));
                entity.insert(Sprite::from_color(color, px));
                entity.with_children(|parent| {
                    parent.spawn((
                        Mesh2d(meshes.add(Circle::new(radius * 0.62))),
                        MeshMaterial2d(materials.add(color.lighter(0.2))),
                        Transform::from_translation(Vec3::new(0.0, 0.0, 0.1)),
                    ));
                    parent.spawn((
                        Mesh2d(meshes.add(Annulus::new(radius * 0.26, radius * 0.38))),
                        MeshMaterial2d(materials.add(color.darker(0.35))),
                        Transform::from_translation(Vec3::new(0.0, 0.0, 0.2)),
                    ));
                    // The pipe the load leaves by, over one corner of the
                    // base, in the color of whoever draws through it: every
                    // other part is the seam's own gold, which would leave a
                    // rival's refinery reading as unclaimed ground.
                    parent.spawn((
                        Sprite::from_color(pipe, Vec2::new(radius * 0.9, radius * 0.18)),
                        Transform::from_translation(Vec3::new(radius * 0.45, -radius * 0.6, 0.2)),
                    ));
                });
            }
            Shape::Lab => {
                // A base with a darker vent bar across it.
                let px = Vec2::new(size.width as f32, size.height as f32) * CELL_PX * 0.85;
                entity.insert(Sprite::from_color(color, px));
                entity.with_children(|parent| {
                    parent.spawn((
                        Sprite::from_color(
                            color.darker(0.3),
                            Vec2::new(radius * 1.1, radius * 0.3),
                        ),
                        Transform::from_translation(Vec3::new(0.0, 0.0, 0.1)),
                    ));
                });
            }
            Shape::Tank { sieged } => {
                // Rolling, the hull is square to its heading and the barrel
                // runs out of its nose: where the barrel points is where the
                // gun can fire.
                //
                // Planted, it draws no barrel. A form with no speed is drawn
                // square to the map whatever its look, so a barrel would
                // assert a heading the sieged gun does not have — it traverses
                // and answers whatever comes into reach from any side. What
                // says "planted" instead is the brace on each flank and the
                // ring its gun turns in.
                let hull = Vec2::new(radius * 1.1, radius * 1.2);
                entity.insert(Sprite::from_color(color, hull));
                entity.with_children(|parent| {
                    if sieged {
                        parent.spawn((
                            Mesh2d(meshes.add(Annulus::new(radius * 0.34, radius * 0.46))),
                            MeshMaterial2d(materials.add(color.lighter(0.2))),
                            Transform::from_translation(Vec3::new(0.0, 0.0, 0.1)),
                        ));
                        for flank in [-1.0, 1.0] {
                            parent.spawn((
                                Sprite::from_color(
                                    color.darker(0.3),
                                    Vec2::new(radius * 0.3, radius * 0.9),
                                ),
                                Transform::from_translation(Vec3::new(
                                    flank * radius * 0.7,
                                    0.0,
                                    0.1,
                                )),
                            ));
                        }
                    } else {
                        let barrel = Vec2::new(radius * 0.22, radius);
                        parent.spawn((
                            Sprite::from_color(color.lighter(0.2), barrel),
                            Transform::from_translation(Vec3::new(0.0, barrel.y * 0.55, 0.1)),
                        ));
                    }
                });
            }
            Shape::Square => {
                let px = Vec2::new(size.width as f32, size.height as f32) * CELL_PX * 0.85;
                entity.insert(Sprite::from_color(color, px));
            }
            Shape::Burrow => {
                // A low mound: a wide flattened disc with a darker slit across
                // it, the body under the ground and the ground closed over it.
                entity.insert((
                    Mesh2d(meshes.add(Ellipse::new(radius * 0.95, radius * 0.6))),
                    MeshMaterial2d(materials.add(color.darker(0.08))),
                ));
                entity.with_children(|parent| {
                    parent.spawn((
                        Mesh2d(meshes.add(Rectangle::new(radius * 1.2, radius * 0.16))),
                        MeshMaterial2d(materials.add(color.darker(0.3))),
                        Transform::from_translation(Vec3::new(0.0, 0.0, 0.1)),
                    ));
                });
            }
            Shape::Warren => {
                // A wide mound filling the footprint, three holes across its
                // face where bodies go down.
                entity.insert((
                    Mesh2d(meshes.add(Ellipse::new(radius * 0.95, radius * 0.75))),
                    MeshMaterial2d(materials.add(color)),
                ));
                entity.with_children(|parent| {
                    for (lane, lift) in [(-0.5, -0.15), (0.0, 0.25), (0.5, -0.15)] {
                        parent.spawn((
                            Mesh2d(meshes.add(Ellipse::new(radius * 0.18, radius * 0.12))),
                            MeshMaterial2d(materials.add(color.darker(0.45))),
                            Transform::from_translation(Vec3::new(
                                radius * lane,
                                radius * lift,
                                0.1,
                            )),
                        ));
                    }
                });
            }
            Shape::Hole => {
                // A lighter rim around a dark hole: a way down, nothing standing
                // on the ground but its lip.
                entity.insert((
                    Mesh2d(meshes.add(Circle::new(radius * 0.85))),
                    MeshMaterial2d(materials.add(color.lighter(0.1))),
                ));
                entity.with_children(|parent| {
                    parent.spawn((
                        Mesh2d(meshes.add(Circle::new(radius * 0.5))),
                        MeshMaterial2d(materials.add(color.darker(0.5))),
                        Transform::from_translation(Vec3::new(0.0, 0.0, 0.1)),
                    ));
                });
            }
            Shape::Worm => {
                // Three discs nose to tail along the body's length, the head
                // lighter, so the crawl reads which way it goes.
                entity.insert((
                    Mesh2d(meshes.add(Circle::new(radius * 0.42))),
                    MeshMaterial2d(materials.add(color)),
                ));
                entity.with_children(|parent| {
                    parent.spawn((
                        Mesh2d(meshes.add(Circle::new(radius * 0.36))),
                        MeshMaterial2d(materials.add(color.lighter(0.15))),
                        Transform::from_translation(Vec3::new(0.0, radius * 0.55, 0.1)),
                    ));
                    parent.spawn((
                        Mesh2d(meshes.add(Circle::new(radius * 0.32))),
                        MeshMaterial2d(materials.add(color.darker(0.15))),
                        Transform::from_translation(Vec3::new(0.0, -radius * 0.55, 0.1)),
                    ));
                });
            }
            Shape::TunnelEnd => {
                // A square base, a dark arched mouth at its heart and a
                // lighter post either side of it.
                let px = Vec2::new(size.width as f32, size.height as f32) * CELL_PX * 0.85;
                let post = Vec2::new(radius * 0.18, radius * 0.9);
                entity.insert(Sprite::from_color(color, px));
                entity.with_children(|parent| {
                    parent.spawn((
                        Mesh2d(meshes.add(Ellipse::new(radius * 0.45, radius * 0.55))),
                        MeshMaterial2d(materials.add(color.darker(0.5))),
                        Transform::from_translation(Vec3::new(0.0, 0.0, 0.1)),
                    ));
                    for side in [-1.0, 1.0] {
                        parent.spawn((
                            Sprite::from_color(color.lighter(0.2), post),
                            Transform::from_translation(Vec3::new(side * radius * 0.62, 0.0, 0.2)),
                        ));
                    }
                });
            }
            Shape::Stalker => {
                // A small body on four long legs splayed to the corners: a
                // walker, not a runner.
                let leg = Vec2::new(radius * 0.12, radius * 1.7);
                entity.insert((
                    Mesh2d(meshes.add(Circle::new(radius * 0.45))),
                    MeshMaterial2d(materials.add(color)),
                ));
                entity.with_children(|parent| {
                    for quarter in 0..4 {
                        let angle = std::f32::consts::FRAC_PI_4
                            + quarter as f32 * std::f32::consts::FRAC_PI_2;
                        parent.spawn((
                            Sprite::from_color(color.darker(0.3), leg),
                            Transform::from_translation(Vec3::new(0.0, 0.0, -0.1))
                                .with_rotation(Quat::from_rotation_z(angle)),
                        ));
                    }
                    parent.spawn((
                        Mesh2d(meshes.add(Circle::new(radius * 0.18))),
                        MeshMaterial2d(materials.add(color.lighter(0.25))),
                        Transform::from_translation(Vec3::new(0.0, radius * 0.15, 0.1)),
                    ));
                });
            }
            Shape::StiltWalker => {
                // An upright body high on two long legs in a wide stride, a
                // foot under each: the walker that steps up and down cliffs.
                let leg = Vec2::new(radius * 0.1, radius * 1.3);
                let foot = Vec2::new(radius * 0.3, radius * 0.1);
                entity.insert((
                    Mesh2d(meshes.add(Rectangle::new(radius * 0.5, radius * 0.6))),
                    MeshMaterial2d(materials.add(color)),
                ));
                entity.with_children(|parent| {
                    for side in [-1.0_f32, 1.0] {
                        parent.spawn((
                            Sprite::from_color(color.darker(0.3), leg),
                            Transform::from_translation(Vec3::new(
                                side * radius * 0.35,
                                -radius * 0.55,
                                -0.1,
                            ))
                            .with_rotation(Quat::from_rotation_z(side * 0.4)),
                        ));
                        parent.spawn((
                            Sprite::from_color(color.darker(0.45), foot),
                            Transform::from_translation(Vec3::new(
                                side * radius * 0.6,
                                -radius * 1.15,
                                -0.1,
                            )),
                        ));
                    }
                    parent.spawn((
                        Mesh2d(meshes.add(Circle::new(radius * 0.2))),
                        MeshMaterial2d(materials.add(color.lighter(0.25))),
                        Transform::from_translation(Vec3::new(0.0, radius * 0.5, 0.1)),
                    ));
                });
            }
            Shape::Tusker => {
                // A broad hunched body filling the footprint, a head at the
                // front and two pale tusks curving forward from it.
                let tusk = Vec2::new(radius * 0.1, radius * 0.6);
                entity.insert((
                    Mesh2d(meshes.add(Ellipse::new(radius * 0.85, radius * 0.7))),
                    MeshMaterial2d(materials.add(color)),
                ));
                entity.with_children(|parent| {
                    parent.spawn((
                        Mesh2d(meshes.add(Circle::new(radius * 0.3))),
                        MeshMaterial2d(materials.add(color.darker(0.2))),
                        Transform::from_translation(Vec3::new(0.0, radius * 0.6, 0.1)),
                    ));
                    for side in [-1.0_f32, 1.0] {
                        parent.spawn((
                            Sprite::from_color(color.lighter(0.5), tusk),
                            Transform::from_translation(Vec3::new(
                                side * radius * 0.25,
                                radius * 0.95,
                                0.2,
                            ))
                            .with_rotation(Quat::from_rotation_z(-side * 0.35)),
                        ));
                    }
                });
            }
            Shape::Burster => {
                // A swollen acid sac filling the footprint inside a glowing
                // haze, three bright blisters on its back, a small head at the
                // front and four stubby legs under it.
                let leg = Vec2::new(radius * 0.14, radius * 0.5);
                entity.insert((
                    Mesh2d(meshes.add(Ellipse::new(radius * 1.0, radius * 0.9))),
                    MeshMaterial2d(materials.add(color)),
                ));
                entity.with_children(|parent| {
                    parent.spawn((
                        Mesh2d(meshes.add(Circle::new(radius * 1.25))),
                        MeshMaterial2d(materials.add(color.lighter(0.4).with_alpha(0.3))),
                        Transform::from_translation(Vec3::new(0.0, 0.0, -0.2)),
                    ));
                    for (lane, lift) in [(-0.62, 0.42), (0.62, 0.42), (-0.62, -0.42), (0.62, -0.42)]
                    {
                        parent.spawn((
                            Sprite::from_color(color.darker(0.4), leg),
                            Transform::from_translation(Vec3::new(
                                radius * lane * 1.25,
                                radius * lift,
                                -0.1,
                            ))
                            .with_rotation(Quat::from_rotation_z(-lane * lift * 2.0)),
                        ));
                    }
                    parent.spawn((
                        Mesh2d(meshes.add(Circle::new(radius * 0.28))),
                        MeshMaterial2d(materials.add(color.darker(0.35))),
                        Transform::from_translation(Vec3::new(0.0, radius * 0.9, 0.1)),
                    ));
                    for (lane, lift, blister) in
                        [(0.0, -0.05, 0.38), (-0.45, -0.3, 0.22), (0.45, -0.3, 0.22)]
                    {
                        parent.spawn((
                            Mesh2d(meshes.add(Circle::new(radius * blister))),
                            MeshMaterial2d(materials.add(color.lighter(0.55))),
                            Transform::from_translation(Vec3::new(
                                radius * lane,
                                radius * lift,
                                0.2,
                            )),
                        ));
                    }
                });
            }
            Shape::Brannoch => {
                // The boss's warden, drawn front up as every walker is: a
                // halo of river light under a hulking body of weathered
                // stone, two great shoulders, moss over its back, a horned
                // head with eyes that glow like the ford, and a stone maul
                // held out in its right fist.
                const STONE: Color = Color::srgb(0.34, 0.37, 0.36);
                const MOSS: Color = Color::srgb(0.28, 0.46, 0.24);
                const BONE: Color = Color::srgb(0.86, 0.82, 0.7);
                const GLOW: Color = Color::srgb(0.45, 1.0, 0.9);
                const HALO: Color = Color::srgba(0.3, 0.85, 0.8, 0.16);
                entity.insert((
                    Mesh2d(meshes.add(Ellipse::new(radius * 0.86, radius * 0.7))),
                    MeshMaterial2d(materials.add(STONE)),
                ));
                entity.with_children(|parent| {
                    // The halo, and a darker ring of the river around it.
                    parent.spawn((
                        Mesh2d(meshes.add(Circle::new(radius * 1.3))),
                        MeshMaterial2d(materials.add(HALO)),
                        Transform::from_translation(Vec3::new(0.0, 0.0, -0.3)),
                    ));
                    parent.spawn((
                        Mesh2d(meshes.add(Annulus::new(radius * 1.18, radius * 1.26))),
                        MeshMaterial2d(materials.add(GLOW.with_alpha(0.35))),
                        Transform::from_translation(Vec3::new(0.0, 0.0, -0.25)),
                    ));
                    // Shoulders of stone, lighter at their crowns.
                    for side in [-1.0_f32, 1.0] {
                        parent.spawn((
                            Mesh2d(meshes.add(Circle::new(radius * 0.36))),
                            MeshMaterial2d(materials.add(STONE.lighter(0.08))),
                            Transform::from_translation(Vec3::new(
                                side * radius * 0.68,
                                radius * 0.18,
                                0.1,
                            )),
                        ));
                        parent.spawn((
                            Mesh2d(meshes.add(Circle::new(radius * 0.16))),
                            MeshMaterial2d(materials.add(STONE.lighter(0.2))),
                            Transform::from_translation(Vec3::new(
                                side * radius * 0.72,
                                radius * 0.24,
                                0.15,
                            )),
                        ));
                    }
                    // Moss over the back.
                    for (lane, lift, patch) in [
                        (0.0, -0.3, 0.34),
                        (-0.38, -0.12, 0.2),
                        (0.36, -0.45, 0.18),
                        (0.2, 0.02, 0.14),
                    ] {
                        parent.spawn((
                            Mesh2d(meshes.add(Circle::new(radius * patch))),
                            MeshMaterial2d(materials.add(MOSS)),
                            Transform::from_translation(Vec3::new(
                                radius * lane,
                                radius * lift,
                                0.12,
                            )),
                        ));
                    }
                    // The maul: a haft out of the right fist, a block of stone
                    // at its end.
                    parent.spawn((
                        Sprite::from_color(
                            Color::srgb(0.36, 0.26, 0.16),
                            Vec2::new(radius * 0.12, radius * 0.9),
                        ),
                        Transform::from_translation(Vec3::new(radius * 0.9, radius * 0.55, 0.2))
                            .with_rotation(Quat::from_rotation_z(-0.25)),
                    ));
                    parent.spawn((
                        Sprite::from_color(
                            STONE.darker(0.12),
                            Vec2::new(radius * 0.42, radius * 0.3),
                        ),
                        Transform::from_translation(Vec3::new(radius * 1.02, radius * 0.98, 0.25))
                            .with_rotation(Quat::from_rotation_z(-0.25)),
                    ));
                    // The head, its horns sweeping up and out, and its eyes.
                    parent.spawn((
                        Mesh2d(meshes.add(Circle::new(radius * 0.3))),
                        MeshMaterial2d(materials.add(STONE.darker(0.18))),
                        Transform::from_translation(Vec3::new(0.0, radius * 0.56, 0.3)),
                    ));
                    for side in [-1.0_f32, 1.0] {
                        parent.spawn((
                            Sprite::from_color(BONE, Vec2::new(radius * 0.1, radius * 0.5)),
                            Transform::from_translation(Vec3::new(
                                side * radius * 0.3,
                                radius * 0.82,
                                0.35,
                            ))
                            .with_rotation(Quat::from_rotation_z(-side * 0.7)),
                        ));
                        parent.spawn((
                            Mesh2d(meshes.add(Circle::new(radius * 0.06))),
                            MeshMaterial2d(materials.add(GLOW)),
                            Transform::from_translation(Vec3::new(
                                side * radius * 0.11,
                                radius * 0.64,
                                0.4,
                            )),
                        ));
                    }
                });
            }
            Shape::Boar => {
                // A squat bristled body drawn front up: a darker ridge of
                // bristles down its back, pricked ears, a snout with two
                // small pale tusks and a curl of a tail behind.
                let body = color.darker(0.3);
                entity.insert((
                    Mesh2d(meshes.add(Ellipse::new(radius * 0.62, radius * 0.88))),
                    MeshMaterial2d(materials.add(body)),
                ));
                entity.with_children(|parent| {
                    parent.spawn((
                        Sprite::from_color(
                            body.darker(0.3),
                            Vec2::new(radius * 0.16, radius * 1.1),
                        ),
                        Transform::from_translation(Vec3::new(0.0, -radius * 0.1, 0.1)),
                    ));
                    for side in [-1.0_f32, 1.0] {
                        parent.spawn((
                            Mesh2d(meshes.add(Triangle2d::new(
                                Vec2::new(0.0, radius * 0.2),
                                Vec2::new(-radius * 0.1, -radius * 0.05),
                                Vec2::new(radius * 0.1, -radius * 0.05),
                            ))),
                            MeshMaterial2d(materials.add(body.darker(0.2))),
                            Transform::from_translation(Vec3::new(
                                side * radius * 0.3,
                                radius * 0.62,
                                0.1,
                            ))
                            .with_rotation(Quat::from_rotation_z(-side * 0.4)),
                        ));
                    }
                    parent.spawn((
                        Mesh2d(meshes.add(Ellipse::new(radius * 0.24, radius * 0.18))),
                        MeshMaterial2d(materials.add(body.lighter(0.18))),
                        Transform::from_translation(Vec3::new(0.0, radius * 0.86, 0.15)),
                    ));
                    for side in [-1.0_f32, 1.0] {
                        parent.spawn((
                            Mesh2d(meshes.add(Circle::new(radius * 0.045))),
                            MeshMaterial2d(materials.add(body.darker(0.45))),
                            Transform::from_translation(Vec3::new(
                                side * radius * 0.08,
                                radius * 0.9,
                                0.2,
                            )),
                        ));
                        parent.spawn((
                            Sprite::from_color(
                                color.lighter(0.55),
                                Vec2::new(radius * 0.06, radius * 0.22),
                            ),
                            Transform::from_translation(Vec3::new(
                                side * radius * 0.2,
                                radius * 0.82,
                                0.2,
                            ))
                            .with_rotation(Quat::from_rotation_z(side * 0.5)),
                        ));
                    }
                    parent.spawn((
                        Mesh2d(meshes.add(Annulus::new(radius * 0.06, radius * 0.1))),
                        MeshMaterial2d(materials.add(body.darker(0.2))),
                        Transform::from_translation(Vec3::new(0.0, -radius * 0.92, 0.05)),
                    ));
                });
            }
            Shape::Wraith => {
                // A narrow dart with a swept wing bar behind its nose: the
                // fighter among the fliers, pointing where it flies.
                entity.insert((
                    Mesh2d(meshes.add(Triangle2d::new(
                        Vec2::new(0.0, radius),
                        Vec2::new(-radius * 0.45, -radius * 0.8),
                        Vec2::new(radius * 0.45, -radius * 0.8),
                    ))),
                    MeshMaterial2d(materials.add(color)),
                ));
                entity.with_children(|parent| {
                    parent.spawn((
                        Mesh2d(meshes.add(Rectangle::new(radius * 1.8, radius * 0.22))),
                        MeshMaterial2d(materials.add(color.darker(0.15))),
                        Transform::from_translation(Vec3::new(0.0, -radius * 0.35, 0.1)),
                    ));
                });
            }
            Shape::Observer => {
                // A small disc bearing a lighter lens ring: the flier that only
                // looks.
                entity.insert((
                    Mesh2d(meshes.add(Circle::new(radius * 0.7))),
                    MeshMaterial2d(materials.add(color)),
                ));
                entity.with_children(|parent| {
                    parent.spawn((
                        Mesh2d(meshes.add(Annulus::new(radius * 0.3, radius * 0.45))),
                        MeshMaterial2d(materials.add(color.lighter(0.3))),
                        Transform::from_translation(Vec3::new(0.0, 0.0, 0.1)),
                    ));
                });
            }
            Shape::Arbiter => {
                // A wide saucer with a darker rim and a pale core: the flier
                // that veils what it flies over.
                entity.insert((
                    Mesh2d(meshes.add(Circle::new(radius))),
                    MeshMaterial2d(materials.add(color.darker(0.12))),
                ));
                entity.with_children(|parent| {
                    parent.spawn((
                        Mesh2d(meshes.add(Circle::new(radius * 0.7))),
                        MeshMaterial2d(materials.add(color)),
                        Transform::from_translation(Vec3::new(0.0, 0.0, 0.1)),
                    ));
                    parent.spawn((
                        Mesh2d(meshes.add(Circle::new(radius * 0.25))),
                        MeshMaterial2d(materials.add(color.lighter(0.35))),
                        Transform::from_translation(Vec3::new(0.0, 0.0, 0.2)),
                    ));
                });
            }
            Shape::Pad => {
                // A square pad, lower than a tower's base; the rack on it is
                // drawn from the gun it mounts.
                let px = Vec2::new(size.width as f32, size.height as f32) * CELL_PX * 0.7;
                entity.insert(Sprite::from_color(color, px));
            }
            Shape::Grate => {
                // The depot sunk level with the ground: a darker square the
                // size of its footprint, a lighter bar across each third.
                let px = Vec2::new(size.width as f32, size.height as f32) * CELL_PX * 0.85;
                entity.insert(Sprite::from_color(color.darker(0.35), px));
                entity.with_children(|parent| {
                    for third in [-1.0, 1.0] {
                        parent.spawn((
                            Sprite::from_color(color.darker(0.1), Vec2::new(px.x, px.y * 0.08)),
                            Transform::from_translation(Vec3::new(0.0, third * px.y / 6.0, 0.1)),
                        ));
                    }
                });
            }
        }
        // An ancient on the move carries its roots: four darker squares at the
        // corners of its footprint, which is what tells a walker from a stand
        // that wears the same shape.
        if uprooted(info.type_name()) {
            let px = Vec2::new(size.width as f32, size.height as f32) * CELL_PX * 0.85;
            let root = Vec2::splat(px.x * 0.22);
            entity.with_children(|parent| {
                for (dx, dy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                    parent.spawn((
                        Sprite::from_color(color.darker(0.15), root),
                        Transform::from_translation(Vec3::new(
                            dx * px.x * 0.45,
                            dy * px.y * 0.45,
                            0.1,
                        )),
                    ));
                }
            });
        }
        // Every gun the body carries, drawn where it is mounted: a disc, lighter
        // than the body, round because a shape with a front of its own would be
        // turned by the hull it rides on rather than by where it is trained. Where
        // it points is the bearing line (see `draw_facing`).
        for mount in &def.turrets {
            let gun = meshes.add(Circle::new(
                mount.size().width.min(mount.size().height) as f32 * CELL_PX * 0.3,
            ));
            let gun_color = materials.add(color.lighter(0.25));
            let at = mount_offset(def, mount);
            entity.with_children(|parent| {
                parent.spawn((
                    Mesh2d(gun),
                    MeshMaterial2d(gun_color),
                    Transform::from_translation(at.extend(0.2)),
                ));
            });
        }

        // A body that can walk is drawn facing where it walks; one that cannot is
        // drawn square to the map, however its look moves — a tower aiming turns
        // its facing without turning its walls.
        //
        // Drawn already facing its look, or a spawn — and a form that swaps its
        // silhouette — would turn from wherever the identity rotation points.
        let mut transform = Transform::from_translation(center);
        if def.can_move() {
            transform.rotation = facing_rotation(location.facing);
            entity.insert(Directional);
        }
        entity.insert((
            transform,
            PrevPos(center),
            PrevFacing(location.facing),
            DrawnFacing(location.facing),
            Renderable,
        ));
        // A gun that bears on its own is drawn along its own look, from the
        // bearing it is mounted at.
        if let Some(TurretsComponent(turrets)) = turret {
            let bearings: Vec<Facing> = turrets.iter().map(|turret| turret.bearing).collect();
            entity.insert((PrevBearings(bearings.clone()), DrawnBearings(bearings)));
        }
    }
}

/// Strips the render components of any entity whose type was rewritten or whose
/// owner changed, so [`attach_sprites`] rebuilds it — a gryphon that lands must
/// stop wearing its flight silhouette, and a seized annex must stop wearing the
/// color of the player who lost it.
///
/// `Changed` also fires the tick a component is added, but a freshly spawned
/// entity is not yet [`Renderable`], so only real rewrites pass the filter.
pub fn refresh_changed_sprites(
    mut commands: Commands,
    query: Query<
        Entity,
        (
            Or<(Changed<EntityInfoComponent>, Changed<OwnerComponent>)>,
            With<Renderable>,
        ),
    >,
) {
    for entity in &query {
        commands
            .entity(entity)
            .remove::<(
                Renderable,
                Directional,
                PrevPos,
                PrevFacing,
                DrawnFacing,
                PrevBearings,
                DrawnBearings,
                Mesh2d,
                MeshMaterial2d<ColorMaterial>,
                Sprite,
            )>()
            .despawn_related::<Children>();
    }
}

/// A bearing as a Z rotation for a shape that points `+Y` at rest.
///
/// A bearing runs clockwise from north and a Bevy rotation runs
/// counterclockwise, so one is the other negated.
pub fn facing_rotation(facing: Facing) -> Quat {
    Quat::from_rotation_z(-radians(facing))
}

/// Which way a shape drawn at `facing` points — the direction its facing line
/// traces.
pub fn facing_line(facing: Facing) -> Vec2 {
    let bearing = radians(facing);
    Vec2::new(bearing.sin(), bearing.cos())
}

/// A bearing in radians clockwise from north.
fn radians(facing: Facing) -> f32 {
    facing.to_bits() as f32 / facing::PER_TURN as f32 * std::f32::consts::TAU
}

/// The look drawn `alpha` of the way from `prev` to `curr`, the short way round.
///
/// The simulation's own two bearings and nothing else: a look that changes by no
/// more than the body's turn rate each tick is already smooth, so the drawing has
/// only to fill in between the ticks — the same job it does for position.
fn between(prev: Facing, curr: Facing, alpha: f32) -> Facing {
    let step = (prev.difference(curr) as f32 * alpha) as i32;
    Facing::from_bits(prev.to_bits().wrapping_add(step as i16 as u16))
}

/// Snapshots each sprite's current sim position as the interpolation start, run
/// before the simulation advances (`FixedPreUpdate`).
pub fn record_prev(
    registry: Res<ContentRegistry>,
    mut query: Query<(
        &EntityInfoComponent,
        &LocationComponent,
        &mut PrevPos,
        &mut PrevFacing,
        Option<(&TurretsComponent, &mut PrevBearings)>,
    )>,
) {
    for (info, location, mut prev, mut looked, turrets) in &mut query {
        prev.0 = draw_point(&registry, registry.def(info.type_id()), location.position);
        looked.0 = location.facing;
        if let Some((TurretsComponent(turrets), mut previous)) = turrets {
            previous.0 = turrets.iter().map(|turret| turret.bearing).collect();
        }
    }
}

/// Where a drawn entity's sprite sits for a position: the position itself,
/// lifted if it flies.
fn draw_point(registry: &ContentRegistry, def: &EntityTypeDef, position: FixedUVec2) -> Vec3 {
    world_point(position) + lift(registry, def)
}

/// Snaps a set-down entity's drawing — where it interpolates from, and the
/// look it is drawn at — to where it was set down: one reappearing from off
/// the map, one stepping onto its job, and one stepping back off it.
///
/// Each is a discontinuity, not motion: the entity is set down at a cell
/// chosen for it, facing whatever it faces now, and easing into either slides
/// or swings it into place instead. A distance rule cannot tell the two apart
/// — stepping out of a mine puts a worker beside the cell it went in by, well
/// under any threshold a real step has to clear — so the set-down itself is
/// the signal.
pub fn snap_revealed(
    registry: Res<ContentRegistry>,
    mut revealed: RemovedComponents<HiddenComponent>,
    mut detached: RemovedComponents<AttachedComponent>,
    attached: Query<Entity, Added<AttachedComponent>>,
    mut query: Query<(
        &EntityInfoComponent,
        &LocationComponent,
        &mut PrevPos,
        &mut PrevFacing,
        &mut DrawnFacing,
        &mut Transform,
        Option<&Directional>,
        Option<(&TurretsComponent, &mut PrevBearings, &mut DrawnBearings)>,
    )>,
) {
    let set_down: Vec<Entity> = revealed
        .read()
        .chain(detached.read())
        .chain(attached.iter())
        .collect();
    for entity in set_down {
        let Ok((
            info,
            location,
            mut prev,
            mut looked,
            mut drawn,
            mut transform,
            directional,
            turret,
        )) = query.get_mut(entity)
        else {
            continue;
        };
        prev.0 = draw_point(&registry, registry.def(info.type_id()), location.position);
        looked.0 = location.facing;
        drawn.0 = looked.0;
        if directional.is_some() {
            transform.rotation = facing_rotation(drawn.0);
        }
        // A gun is set down trained where it was set down too.
        if let Some((TurretsComponent(turrets), mut previous, mut shown)) = turret {
            previous.0 = turrets.iter().map(|turret| turret.bearing).collect();
            shown.0 = previous.0.clone();
        }
    }
}

/// The bodies the ticks since the last frame relocated.
#[derive(Resource, Default)]
pub struct Relocated(Vec<SimulationId>);

/// Notes every body the tick relocated (run once per tick, in the game's
/// slot).
pub fn collect_relocations(record: Res<EventRecord>, mut relocated: ResMut<Relocated>) {
    relocated
        .0
        .extend(record.events().iter().filter_map(|event| match event {
            SimulationEvent::EntityRelocated { entity, .. } => Some(*entity),
            _ => None,
        }));
}

/// Snaps the drawing of each entity the ticks since the last frame relocated —
/// where it interpolates from — to where it was set down.
pub fn snap_relocated(
    registry: Res<ContentRegistry>,
    mut relocated: ResMut<Relocated>,
    index: Res<EntityIndex>,
    mut query: Query<(&EntityInfoComponent, &LocationComponent, &mut PrevPos)>,
) {
    for id in relocated.0.drain(..) {
        let Some(entity) = index.alive(id) else {
            continue;
        };
        let Ok((info, location, mut prev)) = query.get_mut(entity) else {
            continue;
        };
        prev.0 = draw_point(&registry, registry.def(info.type_id()), location.position);
    }
}

/// Interpolates each sprite between its previous and current sim position by the
/// fixed-step overstep, turns it toward its look between its two ticks'
/// bearings, and hides off-map and unseen entities and the body of a glimpsed
/// one (run in `Update`).
///
/// Both the walk and the turn are what [`Smoothing`] switches off, leaving each
/// sprite on the tick's own position and look.
pub fn interpolate_sprites(
    fixed: Res<Time<Fixed>>,
    smoothing: Res<Smoothing>,
    registry: Res<ContentRegistry>,
    mut query: Query<(
        &EntityInfoComponent,
        Option<&LocationComponent>,
        &PrevPos,
        &PrevFacing,
        &mut DrawnFacing,
        &mut Transform,
        &mut Visibility,
        Option<&Sighted>,
        Option<&Directional>,
        Option<(&TurretsComponent, &PrevBearings, &mut DrawnBearings)>,
    )>,
) {
    // Unsmoothed, the sprite is drawn on the tick's own position rather than
    // partway from the last one — which is what `alpha` at rest means.
    let alpha = if smoothing.0 {
        fixed.overstep_fraction().clamp(0.0, 1.0)
    } else {
        1.0
    };
    for (
        info,
        location,
        prev,
        looked,
        mut drawn,
        mut transform,
        mut visibility,
        sighted,
        directional,
        turret,
    ) in &mut query
    {
        // Off the map — aboard, inside a site or a mine — there is no body to
        // place and nothing to draw.
        let Some(location) = location else {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        };
        let def = registry.def(info.type_id());
        let current = world_point(location.position) + lift(&registry, def);
        // Snap rather than slide across teleports/reveals.
        transform.translation = if prev.0.distance(current) > 1.5 * CELL_PX {
            current
        } else {
            prev.0.lerp(current, alpha)
        };
        drawn.0 = between(looked.0, location.facing, alpha);
        if directional.is_some() {
            transform.rotation = facing_rotation(drawn.0);
        }
        // The gun's own look, filled in between its own two ticks: a hull driving
        // one way while its gun comes round another is two directions at once, and
        // each is interpolated from where it was.
        if let Some((TurretsComponent(turrets), previous, mut shown)) = turret {
            shown.0 = turrets
                .iter()
                .zip(previous.0.iter())
                .map(|(turret, &was)| between(was, turret.bearing, alpha))
                .collect();
        }
        // Unseen is fog and a glimpse is a presence without a body: neither
        // body is drawn.
        visibility.set_if_neq(match stamped(sighted) {
            Sighting::Unseen | Sighting::Glimpsed => Visibility::Hidden,
            Sighting::Seen => Visibility::Visible,
        });
    }
}

/// The shimmer a glimpse is owed (run in `Update`): a neutral shape the size of
/// the footprint, wherever a glimpsed entity stands, shivering a pixel or two
/// about that point. The shiver and the breathing of the rings advance with
/// the frame clock, `Time<Virtual>`.
///
/// Nothing of the entity itself is drawn — no side color, no type outline, no
/// facing, no lift.
pub fn draw_glimpses(
    mut gizmos: Gizmos,
    registry: Res<ContentRegistry>,
    time: Res<Time<Virtual>>,
    query: Query<
        (&EntityInfoComponent, &Transform, &Sighted),
        (With<Renderable>, Without<HiddenComponent>),
    >,
) {
    /// How strongly the nearer ring is drawn.
    const GLIMPSE_ALPHA: f32 = 0.30;
    /// How much of that the outer ring keeps, so the edge falls away.
    const GLIMPSE_FALLOFF: f32 = 0.45;
    /// How far the rings breathe, as a share of their radius.
    const GLIMPSE_SWELL: f32 = 0.08;
    /// Segments per ring: enough to read as round, few enough to shimmer.
    const GLIMPSE_SEGMENTS: u32 = 18;
    /// How far the rings shiver about the glimpsed point, in pixels.
    const GLIMPSE_SHIVER: f32 = 1.5;

    let now = time.elapsed_secs();
    for (info, transform, sighted) in &query {
        match sighted.0 {
            Sighting::Glimpsed => {}
            Sighting::Seen | Sighting::Unseen => continue,
        }
        let def = registry.def(info.type_id());
        let size = def.location.unwrap().size();
        let seed = info.id().0 as f32;
        let shiver =
            Vec2::new((now * 17.0 + seed).sin(), (now * 23.0 + seed * 0.7).cos()) * GLIMPSE_SHIVER;
        let center = glimpse_center(transform, &registry, def) + shiver;
        // Two rings breathing out of phase, which reads as a distortion in the
        // air rather than an outline of anything: the shape says how much
        // ground is disturbed and nothing about what disturbs it.
        let radius = size.width.max(size.height) as f32 * CELL_PX * 0.45;
        for (ring, phase) in [(0.78, 0.0), (1.0, std::f32::consts::PI)] {
            let swell = 1.0 + (now * 2.6 + seed + phase).sin() * GLIMPSE_SWELL;
            let alpha = GLIMPSE_ALPHA * if ring < 1.0 { 1.0 } else { GLIMPSE_FALLOFF };
            gizmos
                .circle_2d(
                    Isometry2d::from_translation(center),
                    radius * ring * swell,
                    Color::srgba(0.82, 0.86, 0.95, alpha),
                )
                .resolution(GLIMPSE_SEGMENTS);
        }
    }
}

/// The ground point a glimpse of a type of `def` drawn at `transform` is
/// centered on: the drawn position less the type's lift, the cell the entity
/// is over.
pub fn glimpse_center(
    transform: &Transform,
    registry: &ContentRegistry,
    def: &EntityTypeDef,
) -> Vec2 {
    transform.translation.truncate() - lift(registry, def).truncate()
}

/// What the watched perspective judges an entity by — see [`sighting_judge`].
#[derive(Debug, Clone, Copy)]
pub(crate) enum SightingJudge {
    /// Everything is seen: the fog is lifted, or the perspective is the whole
    /// map.
    Everything,
    /// A seat's declared senses, the watched side's.
    Seat {
        /// The player whose side is watched.
        player: PlayerId,
        /// How the seat sees through the fog.
        vision: AiVision,
        /// How the seat makes out what is concealed.
        detection: AiDetection,
    },
    /// A watched player id with no seat, which makes out nothing.
    NoSeat,
}

/// System set for the keys that choose what the world view shows.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct ChoosesView;

/// System set for everything that reads the sighting stamp
/// [`refresh_sightings`] writes, ordered after that pass.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct ReadsSightings;

/// The view a picture of the world is judged from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ViewKey {
    /// The tick the picture shows.
    tick: u32,
    /// The player whose side is viewed, or none for the whole map.
    viewed: Option<PlayerId>,
    /// The fog reveal.
    reveal: FogReveal,
}

impl ViewKey {
    /// The view this node shows now.
    pub fn of(session: &GameSession, watch: &ObserverPerspective, reveal: FogReveal) -> Self {
        Self {
            tick: session.tick(),
            viewed: viewed_player(session, watch),
            reveal,
        }
    }
}

/// Stamps every drawn entity with what this node's perspective makes of it
/// (run in `Update`): the local player's side, the side a spectator watches,
/// or everything when the spectator watches the whole map or the fog is
/// lifted.
///
/// The pass runs once per change of the view ([`ViewKey`]), and writes a
/// stamp only where it differs from the one already there; a freshly attached
/// sprite is stamped the frame it appears. The viewed seat's senses are
/// resolved once per pass.
pub fn refresh_sightings(world: &mut World, mut last: Local<Option<ViewKey>>) {
    let key = ViewKey::of(
        world.resource::<GameSession>(),
        world.resource::<ObserverPerspective>(),
        *world.resource::<FogReveal>(),
    );
    let unchanged = *last == Some(key);
    *last = Some(key);
    let judge = sighting_judge(world);
    let drawn: Vec<(Entity, bool)> = world
        .query_filtered::<(Entity, Has<Sighted>), With<Renderable>>()
        .iter(world)
        .collect();
    for (entity, stamped) in drawn {
        if unchanged && stamped {
            continue;
        }
        let sighting = judged(world, judge, entity);
        let mut entity_mut = world.entity_mut(entity);
        match entity_mut.get::<Sighted>() {
            Some(before) if before.0 == sighting => {}
            Some(_) | None => {
                entity_mut.insert(Sighted(sighting));
            }
        }
    }
}

/// What the watched perspective judges entities by this tick: everything
/// under the fog reveal or a whole-map watch, the watched seat's declared
/// senses, or nothing for a watched player without a seat.
pub(crate) fn sighting_judge(world: &World) -> SightingJudge {
    let viewed = viewed_player(
        world.resource::<GameSession>(),
        world.resource::<ObserverPerspective>(),
    );
    match (*world.resource::<FogReveal>(), viewed) {
        (FogReveal::Revealed, _) | (FogReveal::Fogged, None) => SightingJudge::Everything,
        (FogReveal::Fogged, Some(player)) => {
            let declared = world
                .resource::<GameSession>()
                .slot(player)
                .and_then(PlayerSlot::senses);
            match declared {
                Some((vision, detection)) => SightingJudge::Seat {
                    player,
                    vision,
                    detection,
                },
                None => SightingJudge::NoSeat,
            }
        }
    }
}

/// What the perspective `judge` stands for makes of `entity` this tick.
pub(crate) fn judged(world: &World, judge: SightingJudge, entity: Entity) -> Sighting {
    match judge {
        SightingJudge::Everything => Sighting::Seen,
        SightingJudge::NoSeat => Sighting::Unseen,
        SightingJudge::Seat {
            player,
            vision,
            detection,
        } => visibility::sighting(world, player, entity, Senses::Given(vision, detection)),
    }
}

/// Rings a concealed enemy the perspective makes out (run in `Update`): the
/// mark that says a detector, not the eye, is what shows it. A perspective
/// that watches the whole map, or one under the fog reveal, sees everything
/// by right and rings nothing.
pub fn draw_detected(
    mut gizmos: Gizmos,
    session: Res<GameSession>,
    watch: Res<ObserverPerspective>,
    reveal: Res<FogReveal>,
    registry: Res<ContentRegistry>,
    query: Query<
        (
            &EntityInfoComponent,
            &Transform,
            &Sighted,
            Option<&OwnerComponent>,
        ),
        (
            With<Renderable>,
            With<ConcealedComponent>,
            Without<HiddenComponent>,
        ),
    >,
) {
    if reveal.reveals() {
        return;
    }
    let Some(viewed) = viewed_player(&session, &watch) else {
        return;
    };
    for (info, transform, sighted, owner) in &query {
        if !sighted.0.is_seen() {
            continue;
        }
        if session
            .relation(Some(viewed), owner.map(OwnerComponent::player))
            .is_friendly()
        {
            continue;
        }
        let size = registry.def(info.type_id()).location.unwrap().size();
        let radius = size.width.max(size.height) as f32 * CELL_PX * 0.55;
        gizmos.circle_2d(
            transform.translation.truncate(),
            radius,
            Color::srgba(1.0, 0.3, 0.3, 0.9),
        );
    }
}

/// Draws a shadow on the ground under every airborne entity (run in `Update`).
///
/// The lift alone could read as a unit standing further up the map, so the pair
/// is what says "above": the shadow marks the cell the flier actually occupies,
/// and the gap between them is the altitude.
pub fn draw_air_shadows(
    mut gizmos: Gizmos,
    registry: Res<ContentRegistry>,
    query: Query<
        (
            &EntityInfoComponent,
            &Transform,
            &Visibility,
            Option<&Sighted>,
            Has<ConcealedComponent>,
        ),
        (With<Renderable>, Without<HiddenComponent>),
    >,
) {
    const SHADOW: Color = Color::srgba(0.0, 0.0, 0.0, 0.35);

    for (info, transform, visibility, sighted, concealed) in &query {
        if !made_out(visibility, sighted) {
            continue;
        }
        let def = registry.def(info.type_id());
        if !airborne(&registry, def) {
            continue;
        }
        let size = def.location.unwrap().size();
        let ground = transform.translation.truncate() - Vec2::new(0.0, AIR_LIFT_PX);
        // A concealed flier's shadow fades with it.
        gizmos.circle_2d(
            ground,
            size.width.min(size.height) as f32 * CELL_PX * 0.3,
            faded(SHADOW, presence_alpha(sighted, concealed)),
        );
    }
}

/// Draws the selection rings (run in `Update`): around the commanding seat's
/// selection, or what a seat that does not command inspects, and for an
/// observer around every player's selection as well.
pub fn draw_selection(
    mut gizmos: Gizmos,
    session: Res<GameSession>,
    selection: Res<Selection>,
    inspected: Res<input::Inspected>,
    registry: Res<ContentRegistry>,
    map: Res<Map>,
    watch: Res<ObserverPerspective>,
    query: Query<
        (
            &EntityInfoComponent,
            &Transform,
            &Visibility,
            Option<&Sighted>,
            Option<&FieldSourcesComponent>,
            Option<&OwnerComponent>,
        ),
        (With<Renderable>, Without<HiddenComponent>),
    >,
) {
    // A commanding node rings its own selection. A player that no longer
    // commands, defeated or with the game decided, rings only what it
    // inspects — every player's selection is enemy attention, and a player,
    // eliminated or not, knows only what its side knows. An observer
    // rings its inspection first, then every player's selection in that
    // player's color — what each player is doing is half of what a caster
    // narrates.
    let rings: Vec<(&[SimulationId], Color)> = match session.local_role() {
        LocalRole::Player(local) if input::seat_commands(&session) => {
            vec![(selection.get(local), Color::srgb(0.2, 1.0, 0.4))]
        }
        LocalRole::Player(_) => vec![(&inspected.0[..], Color::srgb(0.95, 0.95, 1.0))],
        LocalRole::Observer => std::iter::once((&inspected.0[..], Color::srgb(0.95, 0.95, 1.0)))
            .chain(
                session
                    .player_slots()
                    .map(|slot| (selection.get(slot.id()), player_color(slot.id()))),
            )
            .collect(),
    };
    if rings.iter().all(|(selected, ..)| selected.is_empty()) {
        return;
    }
    let viewed = viewed_player(&session, &watch);
    for (info, transform, visibility, sighted, sources, owner) in &query {
        // A ring around what the perspective only glimpses would give it
        // away: another player's selection is shown only where this side
        // makes the unit out.
        if !made_out(visibility, sighted) {
            continue;
        }
        // Several watchers can hold the same entity — the inspection plus a
        // player's selection, or two players targeting one unit. Equal radii
        // would overlap into one circle showing only the last color, so each
        // ring after the first steps outward and they read as concentric.
        let mut rings_drawn = 0;
        for (selected, color) in &rings {
            if selected.contains(&info.id()) {
                let size = registry.def(info.type_id()).location.unwrap().size();
                // Larger than the sprite so the ring isn't hidden behind it.
                let radius = size.width.max(size.height) as f32
                    * CELL_PX
                    * (0.7 + rings_drawn as f32 * 0.12);
                gizmos.circle_2d(transform.translation.truncate(), radius, *color);
                rings_drawn += 1;
            }
        }
        // A selected source of the viewed side shows how far each field it
        // projects reaches now: what it put on the grid, from the footprint's
        // edge, in the field's own color, on the ground — a flier's field lies
        // under it, not at its altitude. A halted or still-rising source shows no
        // ring, and another side's reach is its own to know, as on the
        // overlay; an observer watching the whole map sees every side's.
        let side_of_view = on_viewed_side(&session, viewed, owner.map(OwnerComponent::player));
        if rings_drawn > 0
            && side_of_view
            && let Some(sources) = sources
        {
            let def = registry.def(info.type_id());
            // A reach is measured from the cells the source is counted on.
            let extent = Form::of(def, map.movement_model()).extent();
            let ground = transform.translation.truncate() - lift(&registry, def).truncate();
            for (source, state) in def.field_sources.iter().zip(&sources.0) {
                let Emitted::Reach(reach) = state.last_emitted else {
                    continue;
                };
                let radius =
                    (reach as f32 + extent.width.max(extent.height) as f32 / 2.0) * CELL_PX;
                gizmos.circle_2d(
                    ground,
                    radius,
                    field_reach_color(&registry, source.field()).with_alpha(0.35),
                );
            }
        }
    }
}

/// How long a cast pulse stays on screen, in ticks — 0.45 s at the nominal
/// cadence. Counted in ticks because it marks something the simulation did: at
/// any game speed, and under any throttle, the ring covers the same stretch of
/// the game rather than the same stretch of wall time.
const PULSE_TICKS: u32 = 9;

/// The moment the frame sees, in ticks, with the fixed step's overstep folded in
/// so a ring grows smoothly between ticks rather than in steps.
fn pulse_now(session: &GameSession, fixed: &Time<Fixed>) -> f32 {
    session.tick() as f32 + fixed.overstep_fraction()
}

/// How far through its [`PULSE_TICKS`] life a pulse started at `started` has
/// come, in `0.0..=1.0` — `None` once it has run out.
fn pulse_progress(now: f32, started: u32) -> Option<f32> {
    let age = now - started as f32;
    (age <= PULSE_TICKS as f32).then(|| (age / PULSE_TICKS as f32).clamp(0.0, 1.0))
}

/// Ring pulses marking skills that have just been cast.
#[derive(Resource, Default)]
pub struct SkillPulses {
    /// Live pulses: what a skill landed on, the footprint a cast aimed at a
    /// cell marks from there — what it summons, else the cell — and the tick
    /// its cast was announced on.
    active: Vec<(SkillTarget, CellSize, u32)>,
}

impl SkillPulses {
    /// What each live pulse marks.
    pub fn pulsed(&self) -> Vec<SkillTarget> {
        self.active.iter().map(|&(target, _, _)| target).collect()
    }
}

/// Starts a pulse for every skill the simulation announced this tick, and drops
/// the expired ones (run once per tick, in the game's slot).
///
/// A refused cast — too little energy, or still cooling down — is never
/// announced and draws nothing. Pruning here keeps the store bounded across a
/// seek, which runs many ticks before anything draws.
///
/// A cast aimed at a cell is pulsed only when the watched perspective makes
/// its caster out.
pub fn collect_skill_pulses(world: &mut World) {
    let tick = world.resource::<GameSession>().tick();
    let judge = sighting_judge(world);
    world.resource_scope(|world, mut pulses: Mut<SkillPulses>| {
        pulses
            .active
            .retain(|&(_, _, started)| tick.saturating_sub(started) <= PULSE_TICKS);
        let index = world.resource::<EntityIndex>();
        let registry = world.resource::<ContentRegistry>();
        for event in world.resource::<EventRecord>().events() {
            let SimulationEvent::SkillCast {
                caster,
                target,
                skill,
            } = event
            else {
                continue;
            };
            let shown = match target {
                SkillTarget::Entity(_) => true,
                SkillTarget::Cell(_) => index
                    .any(*caster)
                    .is_some_and(|entity| judged(world, judge, entity).is_seen()),
            };
            if shown {
                let size = match target {
                    SkillTarget::Cell(_) => summoned_size(registry, *skill),
                    SkillTarget::Entity(_) => CellSize::ONE,
                };
                pulses.active.push((*target, size, tick));
            }
        }
    });
}

/// What a brief place-marker is standing for.
#[derive(Clone, Copy)]
enum PuffKind {
    /// A death left something standing here — a body, or whatever burst out of
    /// the dying thing.
    Bequeathed,
    /// Something went off the map here — boarded, or stepped inside.
    Hidden,
    /// Something came back onto the map here.
    Revealed,
    /// Something was moved across the map at once, from here or to here.
    Relocated,
}

impl PuffKind {
    /// The ring's color, so the kinds read apart at a glance.
    fn color(self, fade: f32) -> Color {
        match self {
            PuffKind::Bequeathed => Color::srgba(0.55, 0.5, 0.45, fade),
            PuffKind::Hidden => Color::srgba(0.45, 0.6, 0.85, fade),
            PuffKind::Revealed => Color::srgba(0.6, 0.85, 0.5, fade),
            PuffKind::Relocated => Color::srgba(0.75, 0.5, 0.9, fade),
        }
    }
}

/// Brief rings marking announcements whose subject may already be dying or off
/// the map, drawn from where the subject stood.
#[derive(Resource, Default)]
pub struct Puffs {
    active: Vec<(FixedUVec2, CellSize, PuffKind, u32)>,
    /// The bodies the watched perspective made out as the last tick ended.
    made_out: BTreeSet<SimulationId>,
}

impl Puffs {
    /// Where each live marker stands, with the footprint it covers.
    pub fn marked(&self) -> Vec<(FixedUVec2, CellSize)> {
        self.active
            .iter()
            .map(|&(position, size, _, _)| (position, size))
            .collect()
    }
}

/// Starts a marker for each remains, hiding, reveal and relocation the tick
/// announced, and drops the expired ones (run once per tick, in the game's
/// slot). A hiding, a reveal or a relocation is marked only when the watched
/// perspective makes its subject out: as the last tick ended for a hiding and
/// a relocation's start, as it stands now for a reveal and a relocation's end.
pub fn collect_puffs(world: &mut World) {
    let tick = world.resource::<GameSession>().tick();
    let judge = sighting_judge(world);
    world.resource_scope(|world, mut puffs: Mut<Puffs>| {
        puffs
            .active
            .retain(|&(_, _, _, started)| tick.saturating_sub(started) <= PULSE_TICKS);
        let index = world.resource::<EntityIndex>();
        let before = std::mem::take(&mut puffs.made_out);
        let made_out_before = |id| before.contains(&id);
        let made_out_now = |id| {
            index
                .any(id)
                .is_some_and(|entity| judged(world, judge, entity).is_seen())
        };
        for event in world.resource::<EventRecord>().events() {
            let marked =
                match event {
                    SimulationEvent::EntitySpawned {
                        entity,
                        cause: SpawnCause::Bequeathed { .. },
                        ..
                    } => Some((*entity, None, PuffKind::Bequeathed)),
                    SimulationEvent::EntityHidden { entity, position } => made_out_before(*entity)
                        .then_some((*entity, Some(*position), PuffKind::Hidden)),
                    SimulationEvent::EntityRevealed { entity, position } => made_out_now(*entity)
                        .then_some((*entity, Some(*position), PuffKind::Revealed)),
                    // Both ends are marked, each judged by what the watched
                    // player makes of the body there, then gated by its cell
                    // when drawn.
                    SimulationEvent::EntityRelocated { entity, from, to } => {
                        if made_out_before(*entity)
                            && let Some(moved) = index.any(*entity)
                        {
                            let size = declared_size(world, moved);
                            puffs.active.push((*from, size, PuffKind::Relocated, tick));
                        }
                        made_out_now(*entity).then_some((*entity, Some(*to), PuffKind::Relocated))
                    }
                    _ => None,
                };
            // A hide or a return announces its place; what a death leaves names
            // only its subject, which stands where it was set down. How much
            // ground the marker covers is the subject's footprint, and a body
            // begins its life dying, so the lookup accepts that stage too.
            if let Some((id, place, kind)) = marked
                && let Some(entity) = index.any(id)
            {
                let whereabouts = entity_def::whereabouts(world, entity);
                let size = declared_size(world, entity);
                let position = match place {
                    Some(position) => position,
                    None => whereabouts,
                };
                puffs.active.push((position, size, kind, tick));
            }
        }
        puffs.made_out = index
            .alive_entries()
            .into_iter()
            .filter(|&(_, entity)| judged(world, judge, entity).is_seen())
            .map(|(id, _)| id)
            .collect();
    });
}

/// Forgets every ring and pulse, and what the last tick made out, when the
/// viewed player or the fog reveal changes (run in `Update`).
pub fn forget_marks_on_view_change(
    session: Res<GameSession>,
    watch: Res<ObserverPerspective>,
    reveal: Res<FogReveal>,
    mut pulses: ResMut<SkillPulses>,
    mut puffs: ResMut<Puffs>,
    mut last: Local<Option<(Option<PlayerId>, FogReveal)>>,
) {
    let view = (viewed_player(&session, &watch), *reveal);
    match *last {
        Some(seen) if seen == view => {}
        Some(_) => {
            pulses.active.clear();
            puffs.active.clear();
            puffs.made_out.clear();
        }
        None => {}
    }
    *last = Some(view);
}

/// Draws each live marker as a ring that grows and fades (run in `Update`).
///
/// A marker over a cell the viewer cannot see is skipped.
pub fn draw_puffs(
    mut gizmos: Gizmos,
    session: Res<GameSession>,
    fixed: Res<Time<Fixed>>,
    grid: Res<VisibilityGrid>,
    watch: Res<ObserverPerspective>,
    reveal: Res<FogReveal>,
    mut puffs: ResMut<Puffs>,
) {
    let now = pulse_now(&session, &fixed);
    puffs
        .active
        .retain(|&(_, _, _, started)| pulse_progress(now, started).is_some());

    for &(position, size, kind, started) in &puffs.active {
        let cell = CellPos::from(position);
        if !reveal.reveals() && !sees(&session, &watch, &grid, cell.x, cell.y) {
            continue;
        }
        let Some(progress) = pulse_progress(now, started) else {
            continue;
        };
        // Grows with the footprint, so a marker reads as belonging to what stood
        // there rather than always being unit-sized.
        let span = size.width.max(size.height) as f32;
        let radius = CELL_PX * span * (0.2 + 0.4 * progress);
        gizmos.circle_2d(
            world_point(position).truncate(),
            radius,
            kind.color(1.0 - progress),
        );
    }
}

/// Draws an expanding ring on what a skill landed on for a moment after it
/// goes off (run in `Update`).
///
/// The ring marks the aim rather than the caster: the thing struck, healed or
/// buffed, and the ground itself for a cast that landed on a cell — which is
/// what a body spent by a raise leaves behind to mark. An aim the local player
/// cannot see draws nothing.
pub fn draw_skill_pulses(
    mut gizmos: Gizmos,
    session: Res<GameSession>,
    map: Res<Map>,
    fixed: Res<Time<Fixed>>,
    grid: Res<VisibilityGrid>,
    watch: Res<ObserverPerspective>,
    reveal: Res<FogReveal>,
    mut pulses: ResMut<SkillPulses>,
    rendered: Query<
        (
            &EntityInfoComponent,
            &Transform,
            &Visibility,
            Option<&Sighted>,
        ),
        (With<Renderable>, Without<HiddenComponent>),
    >,
) {
    let now = pulse_now(&session, &fixed);
    pulses
        .active
        .retain(|&(_, _, started)| pulse_progress(now, started).is_some());

    for &(target, size, started) in &pulses.active {
        let at = match target {
            SkillTarget::Entity(id) => rendered
                .iter()
                .find(|(info, _, visibility, sighted)| {
                    info.id() == id && made_out(visibility, *sighted)
                })
                .map(|(_, transform, _, _)| transform.translation),
            SkillTarget::Cell(cell) => {
                (reveal.reveals() || sees(&session, &watch, &grid, cell.x, cell.y)).then(|| {
                    // A summon of a body the map cannot hold sets nothing down;
                    // its pulse marks the aimed cell.
                    let middle = if map.fits(size) {
                        map.location_at_clamped(cell, size).middle()
                    } else {
                        cell.middle()
                    };
                    world_point(middle)
                })
            }
        };
        let Some(at) = at else {
            continue;
        };
        // Expand and fade over the pulse's life.
        let Some(progress) = pulse_progress(now, started) else {
            continue;
        };
        let radius = CELL_PX * (0.35 + 0.55 * progress) * size.width.max(size.height) as f32;
        gizmos.circle_2d(
            at.truncate(),
            radius,
            Color::srgba(1.0, 0.85, 0.35, 1.0 - progress),
        );
    }
}

/// Draws the ring a caster closes while it works at a cast (run in `Update`).
///
/// A cast that is not instant holds its caster still for the ticks before the
/// effect lands: the ring, sized to the caster's footprint, draws inward over
/// that stretch and closes on the tick it goes off, so the work shows and not
/// only its result. A caster the local player cannot see draws nothing.
pub fn draw_casts(
    mut gizmos: Gizmos,
    registry: Res<ContentRegistry>,
    casters: Query<
        (
            &CastComponent,
            &EntityInfoComponent,
            &OrderQueueComponent,
            Option<&StatsComponent>,
            &Transform,
            &Visibility,
            Option<&Sighted>,
        ),
        (With<Renderable>, Without<HiddenComponent>),
    >,
) {
    for (cast, info, orders, stats, transform, visibility, sighted) in &casters {
        // Only while the caster is still working at it: past its point the
        // cast has gone off, and what is left is the caster standing.
        match cast.stage {
            CastStage::Working if cast.phase > 0 => {}
            CastStage::Working | CastStage::Holding => continue,
        }
        if !made_out(visibility, sighted) {
            continue;
        }
        let Some(point) = cast_point(&registry, orders, stats) else {
            continue;
        };
        let progress = (cast.phase as f32 / point as f32).clamp(0.0, 1.0);
        // Cells across the caster's footprint; a type with no location has no
        // body to ring.
        let span = match registry.def(info.type_id()).location.as_ref() {
            Some(location) => {
                let size = location.size();
                size.width.max(size.height) as f32
            }
            None => continue,
        };
        gizmos.circle_2d(
            transform.translation.truncate(),
            span * CELL_PX * (0.95 - 0.5 * progress),
            Color::srgba(0.72, 0.45, 1.0, 0.25 + 0.6 * progress),
        );
    }
}

/// The tick of a cast's work the effect lands on, or `None` when what is being
/// cast lands the moment it is ordered.
fn cast_point(
    registry: &ContentRegistry,
    orders: &OrderQueueComponent,
    stats: Option<&StatsComponent>,
) -> Option<u32> {
    let (skill, _) = orders
        .0
        .iter()
        .find_map(|entry| entry.order.cast_params())?;
    let SkillCaster::Entity { casting, .. } = &registry.skill_def(skill)?.caster else {
        return None;
    };
    match casting {
        Casting::Transient | Casting::Instant => None,
        Casting::Delayed { point, .. } => stats?.quantity_ticks(*point),
    }
}

/// Draws each shot in flight as a dot sliding from its origin toward its impact
/// (run in `Update`).
///
/// The simulation stores no position for a shot — only the ticks it was released on
/// and lands on — so the dot is interpolated here. A shot over cells the local
/// player cannot see is not drawn, so a shell fired out of unexplored terrain
/// reveals nothing.
pub fn draw_shots(
    mut gizmos: Gizmos,
    session: Res<GameSession>,
    fixed: Res<Time<Fixed>>,
    impacts: Res<PendingImpacts>,
    registry: Res<ContentRegistry>,
    grid: Res<VisibilityGrid>,
    watch: Res<ObserverPerspective>,
    reveal: Res<FogReveal>,
    targets: Query<(&EntityInfoComponent, &Transform), With<Renderable>>,
) {
    let tick = session.tick();
    let overstep = fixed.overstep_fraction();
    for shot in impacts.in_flight() {
        let flight = shot.lands_on_tick.saturating_sub(shot.emitted_on_tick);
        if flight == 0 {
            continue;
        }
        let elapsed = tick.saturating_sub(shot.emitted_on_tick) as f32 + overstep;
        let progress = (elapsed / flight as f32).clamp(0.0, 1.0);

        // Drawn from where the simulation released it, which is where the weapon
        // that fired it sits: the middle of a body for its own weapon, the corner a
        // turret is mounted on for that gun's, and the holder for a garrisoned
        // archer whose own bearer stands nowhere.
        let from = world_point(shot.origin);
        // A shot following an entity is drawn heading to it; one sent to a cell,
        // or whose target went off the map or is gone, heads to its impact point.
        let to = targets
            .iter()
            .find(|(info, _)| Following::Target(info.id()) == shot.target)
            .map(|(_, transform)| transform.translation)
            .unwrap_or_else(|| world_point(shot.impact));
        let at = from.lerp(to, progress);

        let cell = CellPos::new(
            (at.x / CELL_PX).max(0.0) as u32,
            (-at.y / CELL_PX).max(0.0) as u32,
        );
        if !reveal.reveals() && !sees(&session, &watch, &grid, cell.x, cell.y) {
            continue;
        }
        // Shapes tell the kinds apart; the color is shared so every shot in the air
        // reads as the same class of thing at a glance.
        let at = at.truncate();
        match shot_shape(registry.projectile_name(shot.projectile)) {
            ShotShape::Arrow => {
                let along = (to - from).truncate().normalize_or_zero() * CELL_PX * 0.22;
                gizmos.line_2d(at - along, at + along, SHOT_COLOR);
            }
            ShotShape::Ball { radius } => {
                gizmos.circle_2d(at, radius, SHOT_COLOR);
            }
            ShotShape::Shell { circumradius } => {
                gizmos.primitive_2d(
                    &RegularPolygon::new(circumradius, 3),
                    Isometry2d::from_translation(at),
                    SHOT_COLOR,
                );
            }
        }
    }
}

/// How one projectile kind is drawn.
enum ShotShape {
    /// A short line lying along the flight direction.
    Arrow,
    /// A circle.
    Ball {
        /// Radius in pixels.
        radius: f32,
    },
    /// A triangle, for a shot that bursts on arrival.
    Shell {
        /// Distance from the center to a corner, in pixels.
        circumradius: f32,
    },
}

/// The shape a projectile kind is drawn as, by its registered name.
///
/// An unregistered or unnamed kind falls back to a plain ball rather than
/// vanishing, so a content addition is visible before it is styled.
fn shot_shape(name: Option<&str>) -> ShotShape {
    match name {
        Some("arrow") => ShotShape::Arrow,
        Some("cannonball") => ShotShape::Ball {
            radius: CELL_PX * 0.16,
        },
        Some("shell") => ShotShape::Shell {
            circumradius: CELL_PX * 0.18,
        },
        _ => ShotShape::Ball {
            radius: CELL_PX * 0.1,
        },
    }
}

/// Draws the rally point of each selected own producer or mover still rising:
/// a line from it to the target and a circle marking it (run in `Update`).
pub fn draw_rally(
    mut gizmos: Gizmos,
    session: Res<GameSession>,
    selection: Res<Selection>,
    holders: Query<(
        &EntityInfoComponent,
        &LocationComponent,
        &OwnerComponent,
        &RallyPointComponent,
    )>,
    targets: Query<(
        &EntityInfoComponent,
        &LocationComponent,
        &Visibility,
        Option<&Sighted>,
    )>,
) {
    const COLOR: Color = Color::srgb(1.0, 0.65, 0.2);

    // Rally lines are the commanding seat's UI: a node that commands nothing
    // draws none.
    let Some(local) = session
        .local_player()
        .filter(|_| input::seat_commands(&session))
    else {
        return;
    };
    for (info, location, owner, rally) in &holders {
        if owner.player() != local || !selection.get(local).contains(&info.id()) {
            continue;
        }
        let Some(target) = rally.0 else {
            continue;
        };
        let end = match target {
            // A rallied unit's middle goes to the point itself.
            RallyTarget::Position(position) => world_point(position),
            RallyTarget::Entity(id) => {
                // A vanished target leaves nothing to point at, and one the
                // perspective does not make out is not pointed at.
                let Some((_, target_location, target_visibility, target_sighted)) = targets
                    .iter()
                    .find(|(target_info, ..)| target_info.id() == id)
                else {
                    continue;
                };
                if !made_out(target_visibility, target_sighted) {
                    continue;
                }
                world_point(target_location.position)
            }
        };
        let start = world_point(location.position);
        gizmos.line_2d(start.truncate(), end.truncate(), COLOR);
        gizmos.circle_2d(end.truncate(), CELL_PX * 0.3, COLOR);
    }
}

/// Draws a short line from each entity's center along the look it is drawn at
/// (Update): where a body points, or where a gun is trained, each in its own
/// color ([`LOOK_COLOR`], [`BEARING_COLOR`]).
///
/// The drawn look rather than the simulation's own: between two ticks the sprite
/// is partway from one bearing to the next, and a line taken straight from the
/// simulation would run ahead of the shape it is meant to belong to — which, on a
/// placeholder shape, is the direction cue the eye actually follows. Unsmoothed
/// the two are the same thing, so the line still reports the tick exactly when
/// that is what is wanted.
pub fn draw_facing(
    mut gizmos: Gizmos,
    registry: Res<ContentRegistry>,
    query: Query<
        (
            &EntityInfoComponent,
            &DrawnFacing,
            &Transform,
            &Visibility,
            Option<&Directional>,
            Option<&DrawnBearings>,
            Option<&Sighted>,
            Has<ConcealedComponent>,
        ),
        Without<HiddenComponent>,
    >,
) {
    for (info, drawn, transform, visibility, directional, guns, sighted, concealed) in &query {
        if !made_out(visibility, sighted) {
            continue;
        }
        // The traces fade with the body they belong to.
        let alpha = presence_alpha(sighted, concealed);
        let def = registry.def(info.type_id());
        let size = def.location.unwrap().size();
        let length = size.width.min(size.height) as f32 * CELL_PX * 0.6;
        let center = transform.translation.truncate();
        // A body that turns traces where it goes, from its own middle.
        if directional.is_some() {
            let line = facing_line(drawn.bearing());
            gizmos.line_2d(center, center + line * length, faded(LOOK_COLOR, alpha));
        }
        // Each gun traces where it is trained, from where it sits: a hull driving
        // one way with its guns round another shows every one of them, and a keep
        // with a gun at each corner shows four lines from four corners.
        //
        // Scaled to the gun rather than to the body that carries it, so four short
        // lines read as four guns instead of as one shape with spines.
        let Some(guns) = guns else { continue };
        for (mount, &bearing) in def.turrets.iter().zip(guns.bearings()) {
            let at = center + mounted_at(transform, def, mount);
            let reach = mount.size().width.min(mount.size().height) as f32 * CELL_PX * 0.45;
            gizmos.line_2d(
                at,
                at + facing_line(bearing) * reach,
                faded(BEARING_COLOR, alpha),
            );
        }
    }
}

/// Where a mounted gun sits on the drawn body, as an offset from its middle.
fn mount_offset(def: &EntityTypeDef, mount: &TurretMount) -> Vec2 {
    let footprint = def.location.unwrap().size();
    let middle = |at: u32, span: u32, whole: u32| {
        (at as f32 + span as f32 / 2.0 - whole as f32 / 2.0) * CELL_PX
    };
    Vec2::new(
        middle(mount.origin().x, mount.size().width, footprint.width),
        -middle(mount.origin().y, mount.size().height, footprint.height),
    )
}

/// The same offset taken through the body's own rotation, so a gun on a hull that
/// turns rides round with it.
fn mounted_at(transform: &Transform, def: &EntityTypeDef, mount: &TurretMount) -> Vec2 {
    let offset = mount_offset(def, mount).extend(0.0);
    (transform.rotation * offset).truncate()
}

/// The rock a cliff cell's ground is drawn toward.
const CLIFF_ROCK: Color = Color::srgb(0.30, 0.26, 0.22);

/// The tile color for a cell: its terrain's, by content name, lighter for
/// every level above the lowest.
pub(crate) fn ground_color(terrain: &str, level: u32) -> Color {
    let color = match terrain {
        "land" => Color::srgb(0.20, 0.34, 0.17),
        "shallow_water" => Color::srgb(0.22, 0.48, 0.62),
        "deep_water" => Color::srgb(0.15, 0.35, 0.6),
        _ => Color::srgb(0.35, 0.33, 0.30), // unknown terrain — bare dirt
    };
    color.lighter(0.08 * level.saturating_sub(1) as f32)
}

/// Spawns a colored tile per cell from the map's terrain, level and slope —
/// cliff cells in rock, ramp cells shaded up their run with a light shaft the
/// way they rise — and a dark wall along every edge up to higher ground no
/// ramp climbs, so the whole playable field is drawn and the void outside it
/// stays the clear color. Ground is static, so the tiles spawn once on
/// entering the game; they despawn with the in-game overlay on teardown.
pub fn spawn_terrain_tiles(
    mut commands: Commands,
    session: Res<GameSession>,
    scenario: Option<Res<CurrentScenario>>,
    live: Res<Map>,
) {
    let Some(map) = map::opened(&session, scenario.as_deref(), &live) else {
        return;
    };

    let (width, height) = (map.width(), map.height());
    let relief = map
        .relief(maps::GROUND)
        .expect("the demo's ground spans levels");
    let level_at = |x: u32, y: u32| relief[(y * width + x) as usize].level;
    let slope_at = |x: u32, y: u32| relief[(y * width + x) as usize].slope;
    let neighbor = |x: u32, y: u32, direction: Direction| {
        let (dx, dy) = direction.step();
        x.checked_add_signed(dx)
            .zip(y.checked_add_signed(dy))
            .filter(|&(nx, ny)| nx < width && ny < height)
    };
    for (i, &terrain) in map.terrain_cells().iter().enumerate() {
        let Some(name) = map.terrains().get(terrain as usize) else {
            continue;
        };
        let (x, y) = (i as u32 % width, i as u32 / width);
        let center = Vec3::new((x as f32 + 0.5) * CELL_PX, -(y as f32 + 0.5) * CELL_PX, 0.0);
        let color = match slope_at(x, y) {
            None => ground_color(name, level_at(x, y)),
            Some(Slope::Cliff(_)) => ground_color(name, level_at(x, y)).mix(&CLIFF_ROCK, 0.6),
            // A ramp is shaded from its foot's level to the next one up by
            // its place along the run.
            Some(ramp @ Slope::Ramp(rises)) => {
                let (behind, ahead) = (
                    run_length(x, y, rises.opposite(), ramp, &slope_at, &neighbor),
                    run_length(x, y, rises, ramp, &slope_at, &neighbor),
                );
                let (foot_x, foot_y) = walk(x, y, rises.opposite(), behind, &neighbor);
                let foot = level_at(foot_x, foot_y);
                let share = (behind + 1) as f32 / (behind + ahead + 2) as f32;
                ground_color(name, foot).mix(&ground_color(name, foot + 1), share)
            }
        };
        commands.spawn((
            Sprite::from_color(color, Vec2::splat(CELL_PX)),
            Transform::from_translation(center),
            InGameUi,
        ));
        match slope_at(x, y) {
            // The way the ramp rises: a shaft along the cell toward that side.
            Some(Slope::Ramp(rises)) => {
                let along = match rises {
                    Direction::North | Direction::South => Vec2::new(CELL_PX * 0.12, CELL_PX * 0.5),
                    Direction::East | Direction::West => Vec2::new(CELL_PX * 0.5, CELL_PX * 0.12),
                    Direction::NorthEast
                    | Direction::SouthEast
                    | Direction::SouthWest
                    | Direction::NorthWest => unreachable!("a ramp rises a cardinal way"),
                };
                commands.spawn((
                    Sprite::from_color(Color::srgba(1.0, 1.0, 1.0, 0.35), along),
                    Transform::from_translation(center + (edge_offset(rises) * 0.3).extend(0.1)),
                    InGameUi,
                ));
            }
            Some(Slope::Cliff(_)) | None => {}
        }
        for edge in Direction::CARDINAL {
            let Some((nx, ny)) = neighbor(x, y, edge) else {
                continue;
            };
            let climbed = match slope_at(x, y) {
                Some(Slope::Ramp(rises)) => rises.crosses(edge),
                Some(Slope::Cliff(_)) | None => false,
            };
            if level_at(nx, ny) <= level_at(x, y) || climbed {
                continue;
            }
            // Higher ground across this edge with no ramp climbing it: a wall.
            commands.spawn((
                Sprite::from_color(Color::srgba(0.0, 0.0, 0.0, 0.55), edge_size_of(edge, 0.35)),
                Transform::from_translation(center + (edge_offset(edge) * 0.65).extend(0.1)),
                InGameUi,
            ));
        }
    }

    // Field overlay between the terrain and the fog (z 0.25), and the fog
    // overlay above it but below entities (z 0.5): one tile per cell each,
    // updated every frame from the grids.
    for y in 0..map.height() {
        for x in 0..map.width() {
            let center = Vec3::new(
                (x as f32 + 0.5) * CELL_PX,
                -(y as f32 + 0.5) * CELL_PX,
                0.25,
            );
            commands.spawn((
                FieldTile { x, y },
                Sprite::from_color(Color::NONE, Vec2::splat(CELL_PX)),
                Transform::from_translation(center),
                InGameUi,
            ));
            let center = Vec3::new((x as f32 + 0.5) * CELL_PX, -(y as f32 + 0.5) * CELL_PX, 0.5);
            commands.spawn((
                FogTile { x, y },
                Sprite::from_color(Color::srgba(0.0, 0.0, 0.0, 1.0), Vec2::splat(CELL_PX)),
                Transform::from_translation(center),
                InGameUi,
            ));
        }
    }
}

/// The tint a covered cell is drawn in, by field name: creep and blight are
/// shown whoever's they are; power where it is the viewed player's own; true
/// sight and the veil where they are the viewed side's, its allies' included,
/// as the simulation reads them; smoke and fog clouds whoever's they are; and
/// all of them to an observer watching the whole map. A cell several fields
/// cover wears them layered in this order.
const CREEP_TINT: Color = Color::srgba(0.55, 0.2, 0.65, 0.5);
const BLIGHT_TINT: Color = Color::srgba(0.16, 0.16, 0.17, 0.6);
const POWER_TINT: Color = Color::srgba(0.25, 0.55, 1.0, 0.28);
const TRUE_SIGHT_TINT: Color = Color::srgba(0.6, 0.9, 1.0, 0.22);
const VEIL_TINT: Color = Color::srgba(0.75, 0.6, 1.0, 0.3);
const SMOKE_TINT: Color = Color::srgba(0.62, 0.62, 0.6, 0.55);
const FOG_CLOUD_TINT: Color = Color::srgba(0.85, 0.88, 0.92, 0.45);

/// Whose coverage of a field the overlay shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shown {
    /// Every relation's: the field marks the ground for all to see.
    Every,
    /// The viewed player's own alone: where another side's reaches is theirs
    /// to know. An observer watching the whole map has no side, and sees
    /// every side's.
    Own,
    /// The viewed player's side's, allies included: what the simulation reads
    /// for the side. An observer watching the whole map sees every side's.
    Friendly,
}

impl Shown {
    /// Whether ground covered by `covering` is shown to `viewed` under this
    /// rule. An observer watching the whole map has no side, and is shown
    /// every side's.
    pub(crate) fn admits(
        self,
        session: &GameSession,
        viewed: Option<PlayerId>,
        covering: &PlayerMask,
    ) -> bool {
        match (self, viewed) {
            (Shown::Every, _) | (Shown::Own | Shown::Friendly, None) => !covering.is_empty(),
            (Shown::Own, Some(player)) => covering.contains(player),
            (Shown::Friendly, Some(player)) => {
                covering.satisfies(session, Relations::FRIENDLY, Some(player))
            }
        }
    }
}

/// The outline color of a field's reach, by content name: the tint its
/// covered cells wear, or for a field that tints no cell — a detector's true
/// sight, the veil — a color of its own.
pub(crate) fn field_reach_color(registry: &ContentRegistry, field: FieldId) -> Color {
    match registry.field_name(field) {
        Some("power") => POWER_TINT.with_alpha(0.9),
        Some("creep") => CREEP_TINT.with_alpha(0.9),
        Some("blight") => Color::srgba(0.55, 0.55, 0.6, 0.9),
        Some("veil") => VEIL_TINT.with_alpha(0.9),
        _ => match registry.field_def(field).detection() {
            Detection::Reveals(_) => TRUE_SIGHT_TINT.with_alpha(0.9),
            Detection::Blind => Color::srgba(0.9, 0.9, 0.9, 0.9),
        },
    }
}

/// The player whose own fields this node draws: the local player, or the
/// side an observer is watching.
pub(crate) fn viewed_player(
    session: &GameSession,
    watch: &ObserverPerspective,
) -> Option<PlayerId> {
    session.local_player().or(watch.0)
}

/// Whether what `owner` holds is on the side `viewed` watches: its own or an
/// ally's. An observer watching the whole map has no side and is shown every
/// side's.
pub(crate) fn on_viewed_side(
    session: &GameSession,
    viewed: Option<PlayerId>,
    owner: Option<PlayerId>,
) -> bool {
    match viewed {
        None => true,
        Some(viewed) => session.relation(Some(viewed), owner).is_friendly(),
    }
}

/// The color of the link from a repairer of `owner`, `stalled` ticks unable to
/// pay, to its patient, as `viewed` sees it: stalled only for a repairer of
/// the viewed side or its allies.
pub fn repair_link_color(
    session: &GameSession,
    viewed: Option<PlayerId>,
    owner: Option<PlayerId>,
    stalled: u32,
) -> Color {
    if stalled > 0 && session.relation(viewed, owner).is_friendly() {
        STALLED_WORK_COLOR
    } else {
        REPAIR_WORK_COLOR
    }
}

/// Tints each field tile by what covers its cell, every shown field layered
/// over the ones before it, once per change of the view ([`ViewKey`]) and
/// whenever a field tile is spawned.
pub fn update_field_overlay(
    session: Res<GameSession>,
    registry: Res<ContentRegistry>,
    fields: Res<FieldGrid>,
    fog: Res<VisibilityGrid>,
    reveal: Res<FogReveal>,
    watch: Res<ObserverPerspective>,
    mut tiles: Query<(&FieldTile, &mut Sprite)>,
    added: Query<(), Added<FieldTile>>,
    mut last: Local<Option<ViewKey>>,
) {
    let view = ViewKey::of(&session, &watch, *reveal);
    if *last == Some(view) && added.is_empty() {
        return;
    }
    *last = Some(view);
    let viewed = viewed_player(&session, &watch);
    let layers = shown_fields(&registry);
    let sight = CoverageSight {
        session: &session,
        viewed,
        fields: &fields,
        fog: &fog,
        reveal: *reveal,
    };
    for (tile, mut sprite) in &mut tiles {
        let cell = CellPos::new(tile.x, tile.y);
        let mut color = Color::NONE;
        for (field, tint, _) in &layers {
            if !shown_coverage(&sight, &layers, *field, cell).is_empty() {
                color = over(color, *tint);
            }
        }
        // Write only on change, as the fog does.
        if sprite.color != color {
            sprite.color = color;
        }
    }
}

/// The fields the overlay draws, each with its tint and whose coverage of it
/// it shows, in the order they are layered.
pub(crate) fn shown_fields(registry: &ContentRegistry) -> Vec<(FieldId, Color, Shown)> {
    [
        ("creep", CREEP_TINT, Shown::Every),
        ("blight", BLIGHT_TINT, Shown::Every),
        ("power", POWER_TINT, Shown::Own),
        ("true_sight", TRUE_SIGHT_TINT, Shown::Friendly),
        ("veil", VEIL_TINT, Shown::Friendly),
        ("smoke", SMOKE_TINT, Shown::Every),
        ("fog_cloud", FOG_CLOUD_TINT, Shown::Every),
    ]
    .into_iter()
    .filter_map(|(name, tint, shown)| registry.field(name).map(|field| (field, tint, shown)))
    .collect()
}

/// Who covers `field` at `cell` as far as the overlay shows the viewer: the
/// coverers its rule for the field admits — a field it does not name shows
/// the viewed player's own coverage alone — and, in a cell the viewed side
/// does not see now, only its own and its allies'. An observer watching the
/// whole map, or a node revealing it, is shown every coverer the rule admits.
pub(crate) fn shown_coverage(
    sight: &CoverageSight,
    layers: &[(FieldId, Color, Shown)],
    field: FieldId,
    cell: CellPos,
) -> PlayerMask {
    let shown = match layers
        .iter()
        .find(|(shown_field, ..)| *shown_field == field)
    {
        Some(&(_, _, shown)) => shown,
        None => Shown::Own,
    };
    let in_sight = sight.reveal.reveals()
        || sight.viewed.is_none_or(|player| {
            match sight
                .fog
                .visibility_to(sight.session, player, cell.x, cell.y)
            {
                CellVisibility::Visible => true,
                CellVisibility::Explored | CellVisibility::Unexplored => false,
            }
        });
    sight
        .fields
        .covered(field, cell)
        .players()
        .filter(|&player| {
            let coverer = PlayerMask::of(player);
            shown.admits(sight.session, sight.viewed, &coverer)
                && (in_sight || Shown::Friendly.admits(sight.session, sight.viewed, &coverer))
        })
        .fold(PlayerMask::EMPTY, |mask, player| {
            mask | PlayerMask::of(player)
        })
}

/// What field coverage is read against: the grids, and whose view.
pub(crate) struct CoverageSight<'a> {
    /// The session the viewer sits in.
    pub session: &'a GameSession,
    /// The player whose view it is; `None` for an observer watching the whole
    /// map.
    pub viewed: Option<PlayerId>,
    /// The field coverage.
    pub fields: &'a FieldGrid,
    /// The fog the viewer sees through.
    pub fog: &'a VisibilityGrid,
    /// Whether the node reveals the whole map.
    pub reveal: FogReveal,
}

/// `tint` laid over `under`, both straight-alpha sRGB.
fn over(under: Color, tint: Color) -> Color {
    let (u, t) = (under.to_srgba(), tint.to_srgba());
    let alpha = t.alpha + u.alpha * (1.0 - t.alpha);
    if alpha <= 0.0 {
        return Color::NONE;
    }
    let channel =
        |top: f32, below: f32| (top * t.alpha + below * u.alpha * (1.0 - t.alpha)) / alpha;
    Color::srgba(
        channel(t.red, u.red),
        channel(t.green, u.green),
        channel(t.blue, u.blue),
        alpha,
    )
}

/// Darkens each fog tile by the local team's knowledge of its cell: black when
/// unexplored, dimmed when explored-but-unseen, clear when visible.
pub fn update_fog_overlay(
    session: Res<GameSession>,
    fog: Res<VisibilityGrid>,
    watch: Res<ObserverPerspective>,
    reveal: Res<FogReveal>,
    mut tiles: Query<(&FogTile, &mut Sprite)>,
) {
    for (tile, mut sprite) in &mut tiles {
        let alpha = if reveal.reveals() {
            0.0
        } else {
            match perspective(&session, &watch, &fog, tile.x, tile.y) {
                CellVisibility::Unexplored => 1.0,
                CellVisibility::Explored => 0.55,
                CellVisibility::Visible => 0.0,
            }
        };
        let color = Color::srgba(0.0, 0.0, 0.0, alpha);
        // Write only on change: an unconditional write re-dirties every
        // fog sprite every frame, and the renderer re-extracts them all.
        if sprite.color != color {
            sprite.color = color;
        }
    }
}

/// Snapshots scouted enemy buildings while visible and draws their last-seen
/// ghost while their cell is remembered but out of sight; purges a ghost once
/// its cell is seen again and the real building is gone.
pub fn draw_ghosts(
    mut gizmos: Gizmos,
    session: Res<GameSession>,
    registry: Res<ContentRegistry>,
    map: Res<Map>,
    fog: Res<VisibilityGrid>,
    watch: Res<ObserverPerspective>,
    reveal: Res<FogReveal>,
    mut ghosts: ResMut<Ghosts>,
    buildings: Query<(
        &EntityInfoComponent,
        &LocationComponent,
        &TagsComponent,
        Option<&OwnerComponent>,
        Option<&Sighted>,
    )>,
) {
    let viewed = viewed_player(&session, &watch);
    let mut seen = HashSet::new();
    for (info, location, tags, owner, sighted) in &buildings {
        // The whole-map view has no rival to remember.
        let own_side = on_viewed_side(&session, viewed, owner.map(OwnerComponent::player));
        if own_side || !tags.contains(tags::BUILDING) {
            continue;
        }
        // A building the perspective only glimpses leaves no ghost: a
        // shimmer is all it was owed while in sight. The stamp judges the
        // whole footprint, so a hall lit only at a corner is seen and
        // snapshotted though its origin cell is not.
        if stamped(sighted).is_seen() {
            seen.insert(info.id());
            let def = registry.def(info.type_id());
            let form = Form::of(def, map.movement_model());
            let size = def
                .location
                .expect("validated content defines a location")
                .size();
            ghosts.0.insert(
                info.id(),
                GhostSprite {
                    footprint: map.location(location.position, form.extent()).footprint(),
                    center: world_point(location.position).truncate(),
                    look: map.location_clamped(location.position, size).footprint(),
                    layers: form.occupies(),
                    solidity: form.solidity(),
                    plane: form.plane(),
                    shape: ghost_shape(info.type_name(), size),
                },
            );
        }
    }

    ghosts.0.retain(|id, ghost| {
        match perspective(
            &session,
            &watch,
            &fog,
            ghost.footprint.origin.x,
            ghost.footprint.origin.y,
        ) {
            // Seen again: keep only if the building is seen there still (else
            // it was destroyed or moved away while we were gone, so drop the
            // stale ghost).
            CellVisibility::Visible => seen.contains(id),
            // Remembered but unseen: draw the ghost in its last-known place,
            // unless the whole map is revealed or the building is seen by
            // another cell of its footprint, when the real entity shows.
            CellVisibility::Explored => {
                if !reveal.reveals() && !seen.contains(id) {
                    let iso = Isometry2d::from_translation(ghost.center);
                    let color = Color::srgba(0.55, 0.55, 0.62, 0.6);
                    match &ghost.shape {
                        GhostShape::Rect { extent } => gizmos.rect_2d(iso, *extent, color),
                        GhostShape::Circle { circumradius } => {
                            gizmos.circle_2d(iso, *circumradius, color);
                        }
                        GhostShape::Polygon {
                            sides,
                            circumradius,
                        } => {
                            gizmos.primitive_2d(
                                &RegularPolygon::new(*circumradius, *sides),
                                iso,
                                color,
                            );
                        }
                    }
                }
                true
            }
            CellVisibility::Unexplored => false,
        }
    });
}

/// The ghost outline for a building of `type_name` occupying `size` cells —
/// matched to what [`attach_sprites`] draws for the live building.
fn ghost_shape(type_name: &str, size: CellSize) -> GhostShape {
    let circumradius = size.width.min(size.height) as f32 * CELL_PX * 0.45;
    match shape_for(type_name) {
        Shape::Hexagon => GhostShape::Polygon {
            sides: 6,
            circumradius,
        },
        Shape::Fortress | Shape::Octagon => GhostShape::Polygon {
            sides: 8,
            circumradius,
        },
        Shape::Circle
        | Shape::Pod
        | Shape::Grub
        | Shape::Hive
        | Shape::Burrow
        | Shape::Warren
        | Shape::Hole
        | Shape::Worm
        | Shape::Stalker
        | Shape::Tusker
        | Shape::Burster
        | Shape::Brannoch
        | Shape::Boar
        | Shape::Observer
        | Shape::Arbiter => GhostShape::Circle { circumradius },
        // Everything else is ghosted by its footprint: the shapes that are
        // squares outright, and the ones whose outline is a square with
        // something drawn on top of it.
        Shape::Square
        | Shape::StiltWalker
        | Shape::Triangle
        | Shape::Diamond
        | Shape::Skeleton
        | Shape::Spawn
        | Shape::Halls
        | Shape::Citadel
        | Shape::Pentagon
        | Shape::Ship
        | Shape::Cross
        | Shape::RepairDrone
        | Shape::Gryphon { .. }
        | Shape::Zeppelin
        | Shape::Overlord
        | Shape::WarWagon
        | Shape::WatchTower
        | Shape::GuardTower
        | Shape::SpiritTower
        | Shape::NerubianTower
        | Shape::Pylon
        | Shape::EntangledMine
        | Shape::Dish
        | Shape::Lab
        | Shape::Refinery
        | Shape::Wraith
        | Shape::Pad
        | Shape::Grate
        | Shape::TunnelEnd
        | Shape::Tank { .. } => GhostShape::Rect {
            extent: Vec2::new(size.width as f32, size.height as f32) * CELL_PX * 0.85,
        },
    }
}

// Colors of the always-on work visualization, one hue per verb — shared by the
// worker links, the job markers, and the rise progress bar so the same
// work reads the same everywhere.
const BUILD_WORK_COLOR: Color = Color::srgb(0.35, 0.55, 1.0);
const HARVEST_WORK_COLOR: Color = Color::srgb(0.85, 0.7, 0.2);
const REPAIR_WORK_COLOR: Color = Color::srgb(0.9, 0.5, 0.9);
/// The ring around a rising entity its crew left, waiting for a worker.
const HALTED_RISE_COLOR: Color = Color::srgb(0.6, 0.6, 0.65);
const TRAIN_WORK_COLOR: Color = Color::srgb(0.3, 0.9, 0.9);
// Matches the HUD's research-button teal, so the bar and the button that
// started it read as the same work.
const RESEARCH_WORK_COLOR: Color = Color::srgb(0.35, 0.75, 0.65);
/// The dot of a passenger of the viewed side's own.
const OWN_PASSENGER_COLOR: Color = Color::srgb(0.4, 0.85, 0.4);
/// The dot of a passenger of an ally of the viewed side.
const ALLY_PASSENGER_COLOR: Color = Color::srgb(0.95, 0.85, 0.35);
/// The dot of a passenger of a side the viewed side fights.
const ENEMY_PASSENGER_COLOR: Color = Color::srgb(1.0, 0.35, 0.35);
/// The dot of a passenger nobody owns.
const UNOWNED_PASSENGER_COLOR: Color = Color::srgb(0.6, 0.6, 0.65);
/// The bar of a running form change.
const MORPH_WORK_COLOR: Color = Color::srgb(0.85, 0.55, 0.25);
/// A repairer that cannot pay for this tick's work.
const STALLED_WORK_COLOR: Color = Color::srgb(1.0, 0.3, 0.25);

/// The outline of a watch's reach.
const WATCH_REACH_COLOR: Color = Color::srgb(0.55, 0.85, 1.0);

/// The coupling between an annex and the primary it stands with.
const ANNEX_BOND_COLOR: Color = Color::srgb(1.0, 0.62, 0.18);

/// The tie between a broodling and the breeder that bred it.
const BROOD_TIE_COLOR: Color = Color::srgb(0.75, 0.45, 0.95);

/// A breeder's progress toward its next birth.
const BROOD_WORK_COLOR: Color = Color::srgb(0.75, 0.45, 0.95);

/// Draws a line from every visible worker to the job it is actively on — a site
/// being raised, a source being worked, or a patient being mended — so who is
/// doing what reads at a glance without the debug overlay (run in `Update`).
///
/// Walking toward a job draws nothing: the link appears when the work does. A
/// repairer of the viewed side or its allies that cannot pay for its work
/// shows its link in the stalled color.
pub fn draw_work_links(
    mut gizmos: Gizmos,
    session: Res<GameSession>,
    watch: Res<ObserverPerspective>,
    // Anchored on the interpolated transforms rather than the stepped sim
    // positions, so the lines glide with the sprites they connect.
    workers: Query<
        (
            &Transform,
            &OrderQueueComponent,
            &Visibility,
            Option<&HarvestComponent>,
            Option<&BuildComponent>,
            Option<&RepairComponent>,
            Option<&Sighted>,
            Option<&OwnerComponent>,
        ),
        Without<HiddenComponent>,
    >,
    targets: Query<(&EntityInfoComponent, &Transform), Without<HiddenComponent>>,
) {
    let viewed = viewed_player(&session, &watch);
    let entity_center = |id: SimulationId| {
        targets
            .iter()
            .find(|(info, _)| info.id() == id)
            .map(|(_, transform)| transform.translation.truncate())
    };

    for (transform, queue, visibility, harvest, build, repair, sighted, owner) in &workers {
        if !made_out(visibility, sighted) {
            continue;
        }
        let Some(entry) = queue.0.front() else {
            continue;
        };
        let (end, color) = match &entry.order {
            Order::Build { .. } => match build.map(|build| build.stage) {
                Some(BuildStage::Raising(site)) => (entity_center(site), BUILD_WORK_COLOR),
                Some(BuildStage::Founding(_) | BuildStage::Joining) | None => continue,
            },
            Order::Harvest { .. } => {
                let Some(source) = harvest.and_then(|harvest| harvest.harvesting) else {
                    continue;
                };
                (entity_center(source), HARVEST_WORK_COLOR)
            }
            Order::Repair { target } => {
                let Some(repair) = repair else {
                    continue;
                };
                let color = repair_link_color(
                    &session,
                    viewed,
                    owner.map(OwnerComponent::player),
                    repair.patience.waited(),
                );
                (entity_center(*target), color)
            }
            Order::Move { .. }
            | Order::Attack { .. }
            | Order::AttackMove { .. }
            | Order::Patrol { .. }
            | Order::Follow { .. }
            | Order::Guard { .. }
            | Order::Train
            | Order::Research { .. }
            | Order::Morph { .. }
            | Order::Board { .. }
            | Order::Load { .. }
            | Order::Unload { .. }
            | Order::Cast { .. }
            | Order::Die => continue,
        };
        let Some(end) = end else {
            continue;
        };
        let start = transform.translation.truncate();
        gizmos.line_2d(start, end, color);
        gizmos.circle_2d(end, CELL_PX * 0.18, color);
    }
}

/// Outlines the reach of each watch in force, for as long as it holds
/// (run in `Update`).
///
/// Without it a scan cast over ground already in sight leaves no mark at all,
/// and a scan is the one skill whose whole effect is what it lets the caster
/// see. Only the watches this node is on the side of are drawn: another
/// player's reveal is not the viewer's to know about.
pub fn draw_watch_reach(
    mut gizmos: Gizmos,
    session: Res<GameSession>,
    watch: Res<ObserverPerspective>,
    watches: Res<Watches>,
) {
    let viewed = viewed_player(&session, &watch);
    for held in watches.in_force() {
        let shown = on_viewed_side(&session, viewed, Some(held.player));
        if !shown {
            continue;
        }
        let bounds = held.patch.bounds();
        let middle = FixedUVec2::new(
            (bounds.min().x + bounds.max().x) / 2,
            (bounds.min().y + bounds.max().y) / 2,
        );
        let center = world_point(middle).truncate();
        // The patch grown by the radius on every side, its corners rounded half
        // a cell beyond the radius, so the outline encloses the outermost cells
        // the watch reveals instead of cutting through their middles: a
        // one-cell patch draws a circle.
        let radius = held.reach as f32;
        let size = Vec2::new(
            held.patch.size.width as f32 + 2.0 * radius,
            held.patch.size.height as f32 + 2.0 * radius,
        );
        gizmos
            .rounded_rect_2d(
                Isometry2d::from_translation(center),
                size * CELL_PX,
                WATCH_REACH_COLOR,
            )
            .corner_radius((radius + 0.5) * CELL_PX);
    }
}

/// Draws each visible broodling's tie to its breeder (run in `Update`): a line
/// from the broodling to the breeder, whether it sits in the breeder's berths
/// or has stepped out onto the ground to change.
pub fn draw_brood_ties(
    mut gizmos: Gizmos,
    // Anchored on the interpolated transforms, so the tie glides with the
    // bodies it joins.
    broodlings: Query<
        (&BredComponent, &Transform, &Visibility, Option<&Sighted>),
        Without<HiddenComponent>,
    >,
    breeders: Query<
        (
            &EntityInfoComponent,
            &Transform,
            &Visibility,
            Option<&Sighted>,
        ),
        Without<HiddenComponent>,
    >,
) {
    for (bred, transform, visibility, sighted) in &broodlings {
        if !made_out(visibility, sighted) {
            continue;
        }
        let Some(end) = breeders
            .iter()
            .find(|(breeder, _, visible, sighted)| {
                breeder.id() == bred.by && made_out(visible, *sighted)
            })
            .map(|(_, transform, _, _)| transform.translation.truncate())
        else {
            continue;
        };
        gizmos.line_2d(transform.translation.truncate(), end, BROOD_TIE_COLOR);
    }
}

/// Draws which primary an annex stands with (run in `Update`): docked, a
/// coupling to the primary whose dock it holds, with a plug at its own end;
/// alone, the same plug in the halted color inside a halted ring.
///
/// The two states read apart at a glance in one vocabulary: a lab bound to its
/// factory is tied to it, and one a liftoff left behind is unplugged and
/// ringed. A coupling needs both ends on screen, so an annex whose primary is
/// under fog draws its plug alone. An annex still rising draws neither: its
/// own rising markers have it until it stands.
pub fn draw_annex_bonds(
    mut gizmos: Gizmos,
    registry: Res<ContentRegistry>,
    // Anchored on the interpolated transforms, so the coupling glides with the
    // buildings it ties together rather than stepping behind them.
    annexes: Query<
        (
            &EntityInfoComponent,
            &AnnexComponent,
            &Transform,
            &Visibility,
            Option<&Sighted>,
        ),
        (Without<HiddenComponent>, Without<RisingComponent>),
    >,
    primaries: Query<
        (
            &EntityInfoComponent,
            &Transform,
            &Visibility,
            Option<&Sighted>,
        ),
        Without<HiddenComponent>,
    >,
) {
    for (info, annex, transform, visibility, sighted) in &annexes {
        if !made_out(visibility, sighted) {
            continue;
        }
        let start = transform.translation.truncate();
        let plug = CELL_PX * 0.18;
        match annex.docked_to {
            Docking::Primary(primary_id) => {
                gizmos.circle_2d(start, plug, ANNEX_BOND_COLOR);
                if let Some(end) = primaries
                    .iter()
                    .find(|(primary, _, visible, sighted)| {
                        primary.id() == primary_id && made_out(visible, *sighted)
                    })
                    .map(|(_, transform, _, _)| transform.translation.truncate())
                {
                    gizmos.line_2d(start, end, ANNEX_BOND_COLOR);
                }
            }
            Docking::Alone => {
                let size = registry.def(info.type_id()).location.unwrap().size();
                let radius = size.width.max(size.height) as f32 * CELL_PX * 0.55;
                gizmos.circle_2d(start, plug, HALTED_RISE_COLOR);
                gizmos.circle_2d(start, radius + 4.0, HALTED_RISE_COLOR);
            }
        }
    }
}

/// Marks the jobs themselves: a ring in the verb's color around a source being
/// worked or an entity being mended, and a dot per counted crew member above
/// it (run in `Update`). A rising entity shows its crew dots too, and a
/// gray ring while it stands halted; its own state is the translucent shape
/// (see [`shade_sprites`]) and the progress bar (see [`draw_status_bars`]).
pub fn draw_work_markers(
    mut gizmos: Gizmos,
    session: Res<GameSession>,
    watch: Res<ObserverPerspective>,
    registry: Res<ContentRegistry>,
    cameras: Query<&Transform, With<Camera2d>>,
    // Anchored on the interpolated transforms, so a ring follows a walking
    // patient instead of stepping cell to cell behind it.
    jobs: Query<
        (
            &EntityInfoComponent,
            &Transform,
            &Visibility,
            Option<&UnderHarvestComponent>,
            Option<&UnderRepairComponent>,
            Option<&RisingComponent>,
            Option<&Sighted>,
        ),
        Without<HiddenComponent>,
    >,
    crew: Query<(
        &EntityInfoComponent,
        Option<&OwnerComponent>,
        &Visibility,
        Option<&Sighted>,
    )>,
) {
    let camera = cameras.single().ok().cloned().unwrap_or_default();
    let viewed = viewed_player(&session, &watch);
    let counted_of = |ids: &BTreeSet<SimulationId>| {
        ids.iter()
            .filter(|&&id| {
                crew.iter()
                    .find(|(member, ..)| member.id() == id)
                    .is_some_and(|(_, owner, visibility, sighted)| {
                        crew_counts(&session, viewed, owner, visibility, sighted)
                    })
            })
            .count()
    };
    for (info, transform, visibility, harvest, repair, rising, sighted) in &jobs {
        if !made_out(visibility, sighted) {
            continue;
        }
        if harvest.is_none() && repair.is_none() && rising.is_none() {
            continue;
        }
        let size = registry.def(info.type_id()).location.unwrap().size();
        let center = transform.translation.truncate();
        let radius = size.width.max(size.height) as f32 * CELL_PX * 0.55;

        let mut counted = 0;
        if let Some(harvest) = harvest {
            gizmos.circle_2d(center, radius, HARVEST_WORK_COLOR);
            counted += counted_of(&harvest.carriers);
        }
        if let Some(repair) = repair {
            gizmos.circle_2d(center, radius + 2.0, REPAIR_WORK_COLOR);
            counted += counted_of(&repair.repairers);
        }
        if let Some(rising) = rising {
            match &rising.attendance {
                RiseAttendance::Crew { workers } => {
                    counted += counted_of(workers);
                }
                RiseAttendance::Halted => {
                    gizmos.circle_2d(center, radius + 4.0, HALTED_RISE_COLOR);
                }
                RiseAttendance::Unattended { .. } => {}
            }
        }

        // The crew count reads as HUD: its offsets pass through the
        // camera's orientation and scale, staying screen-aligned whatever
        // the world's look.
        let anchored = |offset: Vec2| {
            center
                + (camera.rotation
                    * Vec3::new(offset.x * camera.scale.x, offset.y * camera.scale.y, 0.0))
                .truncate()
        };
        let top = size.height as f32 * CELL_PX / 2.0 + 13.0;
        let gap = 7.0;
        let left = -(counted.saturating_sub(1) as f32) * gap / 2.0;
        for i in 0..counted {
            gizmos.circle_2d(
                anchored(Vec2::new(left + i as f32 * gap, top)),
                2.5,
                Color::srgb(0.95, 0.95, 0.98),
            );
        }
    }
}

/// The color of a passenger's dot: by the passenger's side as the viewed
/// player sees it, or, with no viewed player, its owner's color.
pub fn passenger_dot_color(
    session: &GameSession,
    viewed: Option<PlayerId>,
    owner: Option<PlayerId>,
) -> Color {
    match viewed {
        None => owner.map_or(UNOWNED_PASSENGER_COLOR, player_color),
        Some(viewed) => match session.relation(Some(viewed), owner) {
            Relation::Own => OWN_PASSENGER_COLOR,
            Relation::Ally => ALLY_PASSENGER_COLOR,
            Relation::Enemy => ENEMY_PASSENGER_COLOR,
            Relation::Neutral => UNOWNED_PASSENGER_COLOR,
        },
    }
}

/// Whether a crew member is counted on the marker of what it works: one of
/// the viewed side's own, inside the job or on the map, or a rival's the
/// perspective makes out. With no viewed player, every member counts.
pub fn crew_counts(
    session: &GameSession,
    viewed: Option<PlayerId>,
    owner: Option<&OwnerComponent>,
    visibility: &Visibility,
    sighted: Option<&Sighted>,
) -> bool {
    let own_side = on_viewed_side(session, viewed, owner.map(OwnerComponent::player));
    own_side || made_out(visibility, sighted)
}

/// Draws slim bars over entities — energy, then health, then what is left of a
/// timed life, then rise progress while an entity rises, then training
/// progress with a dot per queued unit, then research progress, then a running
/// form change's progress, then a breeder's progress toward its next birth —
/// for whichever of those the entity has (run in `Update`). Whatever fog or
/// hiding keeps off screen stays bare.
#[allow(clippy::too_many_arguments)]
pub fn draw_status_bars(
    mut gizmos: Gizmos,
    registry: Res<ContentRegistry>,
    session: Res<GameSession>,
    watch: Res<ObserverPerspective>,
    index: Res<EntityIndex>,
    owners: Query<&OwnerComponent>,
    cameras: Query<&Transform, With<Camera2d>>,
    // Anchored on the interpolated transforms, so the bars glide with the
    // sprites they sit over.
    query: Query<
        (
            &EntityInfoComponent,
            &Transform,
            &Visibility,
            &PoolsComponent,
            Option<&StatsComponent>,
            Option<&LifetimeComponent>,
            Option<&RisingComponent>,
            Option<&TrainQueueComponent>,
            Option<&TrainComponent>,
            Option<&ResearchComponent>,
            Option<&MorphComponent>,
            Option<&TransporterComponent>,
            Option<&BroodComponent>,
            (
                Option<&Sighted>,
                Option<&BuffsComponent>,
                Option<&TunnelEndComponent>,
                Option<&OwnerComponent>,
            ),
        ),
        Without<HiddenComponent>,
    >,
    link_passengers: Res<LinkPassengers>,
) {
    let camera = cameras.single().ok().cloned().unwrap_or_default();
    let on_fire = registry.entity_buff(ON_FIRE);
    let viewed = viewed_player(&session, &watch);
    for (
        info,
        transform,
        visibility,
        pools,
        stats,
        lifetime,
        rising,
        queue,
        train,
        research,
        morph,
        transporter,
        brood,
        (sighted, buffs, tunnel_end, own),
    ) in &query
    {
        // A glimpse is a presence and no more: nothing about it is read out.
        // A concealed unit made out shows its bars as plainly as any other.
        if !made_out(visibility, sighted) {
            continue;
        }
        let def = registry.def(info.type_id());
        let health = pools.current(PoolId::HEALTH);
        let energy = pools.current(PoolId::ENERGY);
        let size = def.location.unwrap().size();
        let center = transform.translation.truncate();
        let half_width = size.width as f32 * CELL_PX * 0.4;
        let mut y = size.height as f32 * CELL_PX / 2.0 + 4.0;

        // Bars read as HUD, not as paint on the ground: their offsets pass
        // through the camera's own orientation and scale, so they stay
        // screen-aligned whatever the world's look.
        let anchored = move |offset: Vec2| {
            center
                + (camera.rotation
                    * Vec3::new(offset.x * camera.scale.x, offset.y * camera.scale.y, 0.0))
                .truncate()
        };
        let bar = |gizmos: &mut Gizmos, fraction: f32, color: Color, y: f32| {
            let left = Vec2::new(-half_width, y);
            let right = Vec2::new(half_width, y);
            let fill = left.lerp(right, fraction.clamp(0.0, 1.0));
            // Two rows of lines stand in for a filled rect (gizmos have no fill).
            for row in [0.0, 1.0] {
                let offset = Vec2::new(0.0, row);
                gizmos.line_2d(
                    anchored(left + offset),
                    anchored(right + offset),
                    Color::srgba(0.0, 0.0, 0.0, 0.7),
                );
                if fraction > 0.0 {
                    gizmos.line_2d(anchored(left + offset), anchored(fill + offset), color);
                }
            }
        };

        if let (Some(energy), Some(stats)) = (energy, stats)
            && let Some(max) = stats.effective(EntityStatId::MAX_ENERGY)
            && max > FixedU64::ZERO
        {
            let fraction = (energy.to_num::<f32>() / max.to_num::<f32>()).min(1.0);
            bar(&mut gizmos, fraction, Color::srgb(0.45, 0.5, 1.0), y);
            y += 4.0;
        }

        if let (Some(health), Some(stats)) = (health, stats)
            && let Some(max) = stats.effective(EntityStatId::MAX_HEALTH)
            && max > FixedU64::ZERO
        {
            let fraction = (health.to_num::<f32>() / max.to_num::<f32>()).min(1.0);
            // A burning pool reads red whatever it holds.
            let burning = buffs
                .zip(on_fire)
                .is_some_and(|(buffs, id)| buffs.contains(id));
            let color = if burning {
                FIRE_BAR_COLOR
            } else {
                Color::srgb(1.0 - fraction * 0.75, 0.15 + fraction * 0.75, 0.2)
            };
            bar(&mut gizmos, fraction, color, y);
            y += 4.0;
        }

        // What a summon has left of its time, under its health: a thin bar
        // draining as it ages.
        if let (Some(lifetime), Some(stats)) = (lifetime, stats)
            && let Some(limit) = stats.effective_ticks(EntityStatId::LIFETIME)
            && limit > 0
        {
            let left = limit.saturating_sub(lifetime.age);
            bar(
                &mut gizmos,
                left as f32 / limit as f32,
                Color::srgb(0.75, 0.75, 0.85),
                y,
            );
            y += 4.0;
        }

        if let Some(rising) = rising {
            let time = def.rise_time().unwrap_or(1).max(1);
            let fraction = rising.progress as f32 / time as f32;
            bar(&mut gizmos, fraction, BUILD_WORK_COLOR, y);
            y += 4.0;
        }

        if let Some(research) = research {
            let time = registry
                .research_def(research.research)
                .map_or(1, |def| def.research_time)
                .max(1);
            let fraction = research.progress as f32 / time as f32;
            bar(&mut gizmos, fraction, RESEARCH_WORK_COLOR, y);
            y += 4.0;
        }

        if let Some((morph, under_way)) =
            morph.and_then(|morph| morph.as_under_way().map(|under_way| (morph, under_way)))
        {
            // The change's length under the transition's own terms, read from
            // the form the change started from — the one worn now may be an
            // interim form that declares none: a constant is what it says, a
            // stat reads the changing entity's effective value — the same
            // reading the simulation ticks against.
            let time = registry
                .def(morph.from)
                .morphs
                .iter()
                .find(|transition| transition.into_type() == morph.into)
                .and_then(|transition| stats?.quantity_ticks(transition.time()))
                .unwrap_or(1)
                .max(1);
            let fraction = under_way.progress as f32 / time as f32;
            bar(&mut gizmos, fraction, MORPH_WORK_COLOR, y);
            y += 4.0;
        }

        if let (Some(brood), Some(breeder)) = (brood, def.breeder.as_ref()) {
            // The wait for the next birth, under the breeding form's own
            // terms; a brood at its limit holds its progress, and the bar
            // holds with it.
            let period = stats
                .and_then(|stats| stats.quantity_ticks(breeder.period()))
                .unwrap_or(1)
                .max(1);
            let fraction = brood.progress as f32 / period as f32;
            bar(&mut gizmos, fraction, BROOD_WORK_COLOR, y);
            y += 4.0;
        }

        if let Some(front) = queue.and_then(|queue| queue.0.front()) {
            let time = registry
                .entity(front)
                .and_then(|def| def.train_time)
                .unwrap_or(1)
                .max(1);
            let progress = train.map_or(0, |train| train.progress);
            bar(
                &mut gizmos,
                progress as f32 / time as f32,
                TRAIN_WORK_COLOR,
                y,
            );

            // A dot per queued unit above the bar, so the queue depth reads at
            // the trainer without selecting it.
            let queued = queue.map_or(0, |queue| queue.0.len());
            let gap = 7.0;
            let left = -(queued.saturating_sub(1) as f32) * gap / 2.0;
            for i in 0..queued {
                gizmos.circle_2d(
                    anchored(Vec2::new(left + i as f32 * gap, y + 5.0)),
                    2.5,
                    TRAIN_WORK_COLOR,
                );
            }
            y += 10.0;
        }

        // A dot per passenger, like the trainer's queue dots, so a manned
        // bunker or a loaded shelter reads at a glance, each in the color of
        // whose it is; a gateway shows everyone inside its link.
        let aboard: Vec<SimulationId> = match &def.holder {
            Some(Holder::Transporter(_)) => transporter
                .expect("a transporter keeps its passenger list")
                .passengers
                .iter()
                .copied()
                .collect(),
            Some(Holder::Gateway(_)) => {
                let owner = own.map(OwnerComponent::player);
                match links::membership_from(&registry, &session, def, owner, tunnel_end) {
                    Membership::Joined(key) => link_passengers.passengers(key).collect(),
                    Membership::Apart => Vec::new(),
                }
            }
            None => Vec::new(),
        };
        let gap = 7.0;
        let left = -(aboard.len().saturating_sub(1) as f32) * gap / 2.0;
        for (i, &passenger) in aboard.iter().enumerate() {
            let owner = index
                .any(passenger)
                .and_then(|entity| owners.get(entity).ok())
                .map(OwnerComponent::player);
            gizmos.circle_2d(
                anchored(Vec2::new(left + i as f32 * gap, y + 5.0)),
                2.5,
                passenger_dot_color(&session, viewed, owner),
            );
        }
    }
}

/// Shades each drawn entity by its state (run in `Update`): partway through
/// while rising, barely there when concealed and made out, and solid
/// otherwise. The parts a silhouette is drawn from shade with it. Bodies on
/// the ground fade on their own ([`fade_remains`]) and are left alone here.
pub fn shade_sprites(
    mut materials: ResMut<Assets<ColorMaterial>>,
    query: Query<
        (
            &MeshMaterial2d<ColorMaterial>,
            Has<RisingComponent>,
            Has<ConcealedComponent>,
            Option<&Sighted>,
            Option<&Children>,
        ),
        (With<Renderable>, Without<RemainsComponent>),
    >,
    parts: Query<&MeshMaterial2d<ColorMaterial>, Without<RemainsComponent>>,
) {
    /// How strongly an entity still rising is drawn.
    const RISING: f32 = 0.45;

    for (material, rising, concealed, sighted, children) in &query {
        let alpha = if rising {
            RISING
        } else {
            presence_alpha(sighted, concealed)
        };
        let drawn = children
            .into_iter()
            .flatten()
            .filter_map(|&child| parts.get(child).ok())
            .chain(std::iter::once(material));
        for material in drawn {
            // Read first, write only on a change: `get_mut` alone would mark
            // every material dirty every frame.
            if materials
                .get(&material.0)
                .is_some_and(|m| m.color.alpha() != alpha)
                && let Some(mut material) = materials.get_mut(&material.0)
            {
                shade(&mut material, alpha);
            }
        }
    }
}

/// Fades every body on the ground as it decays, so a fresh corpse reads as
/// fresher than one about to go (run in `Update`).
///
/// Everything else is shaded by [`shade_sprites`], which leaves bodies alone.
pub fn fade_remains(
    registry: Res<ContentRegistry>,
    mut materials: ResMut<Assets<ColorMaterial>>,
    query: Query<
        (
            &MeshMaterial2d<ColorMaterial>,
            &EntityInfoComponent,
            &DyingComponent,
            Option<&Children>,
        ),
        (With<Renderable>, With<RemainsComponent>),
    >,
    parts: Query<&MeshMaterial2d<ColorMaterial>, Without<RemainsComponent>>,
) {
    /// How faint the last tick of a body is drawn.
    const FAINTEST: f32 = 0.2;

    for (material, info, dying, children) in &query {
        // A body's countdown is its `lifetime`, the stat the simulation seeded
        // it from — not the dying time every other death runs down.
        let decay = registry
            .def(info.type_id())
            .base_ticks(EntityStatId::LIFETIME)
            .unwrap_or(1)
            .max(1);
        let left = dying.ticks_remaining as f32 / decay as f32;
        let alpha = FAINTEST + (1.0 - FAINTEST) * left.clamp(0.0, 1.0);
        // The parts a silhouette is drawn from carry their own materials — a
        // medic's cross, a tower's turret — and a body fades whole or it reads
        // as half a corpse.
        let drawn = children
            .into_iter()
            .flatten()
            .filter_map(|&child| parts.get(child).ok())
            .chain(std::iter::once(material));
        for material in drawn {
            // Read first, write only on a change, as the shading does.
            if materials
                .get(&material.0)
                .is_some_and(|m| m.color.alpha() != alpha)
                && let Some(mut material) = materials.get_mut(&material.0)
            {
                shade(&mut material, alpha);
            }
        }
    }
}

/// Sets a material's alpha, and the alpha mode that lets the alpha show.
fn shade(material: &mut ColorMaterial, alpha: f32) {
    material.color.set_alpha(alpha);
    material.alpha_mode = if alpha < 1.0 {
        AlphaMode2d::Blend
    } else {
        AlphaMode2d::Opaque
    };
}

/// Draws flames over every entity bearing the fire that the watched player
/// makes out (run in `Update`): three or four tongues rooted along the lower
/// edge of the footprint, their tips flickering from the tick and the entity's
/// id.
pub fn draw_flames(
    mut gizmos: Gizmos,
    registry: Res<ContentRegistry>,
    session: Res<GameSession>,
    cameras: Query<&Transform, With<Camera2d>>,
    query: Query<
        (
            &EntityInfoComponent,
            &Transform,
            &Visibility,
            &BuffsComponent,
            Option<&Sighted>,
        ),
        Without<HiddenComponent>,
    >,
) {
    let Some(on_fire) = registry.entity_buff(ON_FIRE) else {
        return;
    };
    let camera = cameras.single().ok().cloned().unwrap_or_default();
    let tick = session.tick();
    for (info, transform, visibility, buffs, sighted) in &query {
        if !buffs.contains(on_fire) || !made_out(visibility, sighted) {
            continue;
        }
        let size = registry.def(info.type_id()).location.unwrap().size();
        let center = transform.translation.truncate();
        let anchored = |offset: Vec2| {
            center
                + (camera.rotation
                    * Vec3::new(offset.x * camera.scale.x, offset.y * camera.scale.y, 0.0))
                .truncate()
        };
        for tongue in flame_tongues(tick, info.id().0, size) {
            gizmos.line_2d(
                anchored(tongue.root_left),
                anchored(tongue.tip),
                FLAME_OUTER,
            );
            gizmos.line_2d(
                anchored(tongue.root_right),
                anchored(tongue.tip),
                FLAME_OUTER,
            );
            gizmos.line_2d(anchored(tongue.root), anchored(tongue.core), FLAME_INNER);
        }
    }
}

/// One tongue of flame, in offsets from the burning entity's center.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tongue {
    /// Where its left edge meets the ground.
    pub root_left: Vec2,
    /// Where its right edge meets the ground.
    pub root_right: Vec2,
    /// The middle of its base.
    pub root: Vec2,
    /// Its tip.
    pub tip: Vec2,
    /// The top of its brighter core.
    pub core: Vec2,
}

/// The tongues of flame over a footprint of `size` owned by the entity `id` at
/// `tick`: three or four rooted evenly along the lower edge, each leaning and
/// stretching with a hash of the tick, the id and its place in the row.
pub fn flame_tongues(tick: u32, id: u32, size: CellSize) -> impl Iterator<Item = Tongue> {
    let width = size.width as f32 * CELL_PX;
    let bottom = -(size.height as f32) * CELL_PX / 2.0 + 4.0;
    let count = 2 + (size.width as usize).min(2);
    (0..count).map(move |index| {
        let x = -width / 2.0 + width * (index as f32 + 0.5) / count as f32;
        let phase = flicker(tick, id, index as u32);
        let lean = (phase % 7) as f32 - 3.0;
        let height = CELL_PX * (0.45 + (phase % 5) as f32 * 0.08);
        Tongue {
            root_left: Vec2::new(x - CELL_PX * 0.18, bottom),
            root_right: Vec2::new(x + CELL_PX * 0.18, bottom),
            root: Vec2::new(x, bottom),
            tip: Vec2::new(x + lean, bottom + height),
            core: Vec2::new(x + lean * 0.5, bottom + height * 0.5),
        }
    })
}

/// How strongly a concealed unit the perspective makes out is drawn — its
/// own, an ally's, or a detected enemy's — and everything drawn about it.
const CONCEALED_ALPHA: f32 = 0.1;

/// How strongly an entity and everything drawn about it is shown for what the
/// perspective makes of it: faint when concealed and made out, full otherwise.
fn presence_alpha(sighted: Option<&Sighted>, concealed: bool) -> f32 {
    match (stamped(sighted), concealed) {
        (Sighting::Seen, true) => CONCEALED_ALPHA,
        (Sighting::Seen, false) | (Sighting::Glimpsed, _) | (Sighting::Unseen, _) => 1.0,
    }
}

/// `color` with its alpha scaled by `alpha`.
fn faded(color: Color, alpha: f32) -> Color {
    color.with_alpha(color.alpha() * alpha)
}

/// A small hash of the tick, an id and a tongue index, folded to a byte, that
/// the flames flicker by.
fn flicker(tick: u32, id: u32, tongue: u32) -> u32 {
    let mut value = tick
        .wrapping_mul(2_654_435_761)
        .wrapping_add(id.wrapping_mul(40_503))
        .wrapping_add(tongue.wrapping_mul(97));
    value ^= value >> 13;
    value = value.wrapping_mul(0x5bd1_e995);
    (value >> 24) & 0xff
}

/// The size of a strip along a cell's cardinal `edge`, `thickness` cells
/// deep.
fn edge_size_of(edge: Direction, thickness: f32) -> Vec2 {
    match edge {
        Direction::North | Direction::South => Vec2::new(CELL_PX, CELL_PX * thickness),
        Direction::East | Direction::West => Vec2::new(CELL_PX * thickness, CELL_PX),
        Direction::NorthEast
        | Direction::SouthEast
        | Direction::SouthWest
        | Direction::NorthWest => unreachable!("an edge lies a cardinal way"),
    }
}

/// How many cells of the `ramp`'s run continue from the cell at `(x, y)`
/// toward `direction`.
fn run_length(
    x: u32,
    y: u32,
    direction: Direction,
    ramp: Slope,
    slope_at: &impl Fn(u32, u32) -> Option<Slope>,
    neighbor: &impl Fn(u32, u32, Direction) -> Option<(u32, u32)>,
) -> u32 {
    let (mut at, mut count) = ((x, y), 0);
    while let Some(next) =
        neighbor(at.0, at.1, direction).filter(|&(nx, ny)| slope_at(nx, ny) == Some(ramp))
    {
        at = next;
        count += 1;
    }
    count
}

/// The cell `steps` cells from `(x, y)` toward `direction`.
fn walk(
    x: u32,
    y: u32,
    direction: Direction,
    steps: u32,
    neighbor: &impl Fn(u32, u32, Direction) -> Option<(u32, u32)>,
) -> (u32, u32) {
    (0..steps).fold((x, y), |at, _| {
        neighbor(at.0, at.1, direction).expect("a ramp run stays on the map")
    })
}

/// Where a line along a cell's `direction` side sits, from the cell's center.
fn edge_offset(direction: Direction) -> Vec2 {
    let (dx, dy) = direction.step();
    Vec2::new(dx as f32, -(dy as f32)) * CELL_PX * 0.5
}

/// The footprint of what `skill` summons, or a single cell for a skill that
/// summons nothing.
fn summoned_size(registry: &ContentRegistry, skill: SkillId) -> CellSize {
    match registry.skill_def(skill).map(|def| &def.caster) {
        Some(SkillCaster::Entity {
            effect: EntityCastEffect::Summon { entity_type, .. },
            ..
        }) => registry
            .def(*entity_type)
            .location
            .expect("validated content defines a location")
            .size(),
        Some(SkillCaster::Entity { .. } | SkillCaster::Player { .. }) | None => CellSize::ONE,
    }
}

/// The footprint `entity`'s type declares: the size it is drawn at.
fn declared_size(world: &World, entity: Entity) -> CellSize {
    entity_def::of(world, entity)
        .location
        .expect("validated content defines a location")
        .size()
}
