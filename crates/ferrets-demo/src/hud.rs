//! Minimal HUD: a resource bar and a context line for the current selection.

use std::collections::BTreeSet;

use bevy::prelude::*;

use ferrets_bevy::{
    content::{
        cost::Cost,
        coverage::Coverage,
        entity_stats::EntityStatId,
        morph::MorphCancel,
        pool_def::PoolId,
        price::Price,
        registry::ContentRegistry,
        requirement::{Bound, Requirement, Threshold},
        research::ResearchId,
        skills::{EntityCastTarget, SkillCaster, SkillId},
        terrains::Terrains,
    },
    input::PendingInput,
    nav_grid::layer_mask::LayerMask,
    recording::playback::ReplayPlayback,
    scenario::ScenarioObjectives,
    simulation::{
        annex,
        command::{PlayerCommand, SelectMode, SkillCasterRef},
        components::{
            concealed::ConcealedComponent,
            entity_buffs::BuffsComponent,
            entity_info::EntityInfoComponent,
            entity_skills::SkillsComponent,
            entity_stats::StatsComponent,
            hidden::HiddenComponent,
            location::LocationComponent,
            morph::MorphComponent,
            order_queue::{OrderEntry, OrderQueueComponent},
            owner::OwnerComponent,
            pools::{self, PoolsComponent},
            resource::{ResourceCarrierComponent, ResourceSourceComponent},
            rise::{RiseOrigin, RisingComponent},
            stance::StanceComponent,
            train::TrainQueueComponent,
        },
        control_groups::{self, ControlGroups},
        cooldown::Cooldown,
        entity_def::{self, Operation},
        entity_index::EntityIndex,
        game_loop::{
            cast::{self, AimRefusal, Aiming, CastRefusal},
            morph,
            orders::{self, Refusal},
            warp::{self, WarpRefusal},
        },
        order::Order,
        player_research::PlayerResearch,
        player_skills::PlayerSkills,
        requirements,
        resources::PlayerResources,
        selection::Selection,
        session::{
            GameResult, GameSession, Winner, local_role::LocalRole, player_id::PlayerId,
            player_slot::Participation,
        },
        simulation_id::SimulationId,
        statistics::{PlayerTally, Statistics},
        supply, tunnels,
    },
};

use crate::{
    input::{self, AimVerdict, InputMode, Inspected, Leading, TargetedOrder},
    render::{self, Sighted},
    states::{GameState, InGameUi},
    time::{self, SpeedStep},
};

/// A raised card button at rest.
pub const BUTTON_NORMAL: Color = Color::srgb(0.20, 0.20, 0.24);
const BUTTON_HOVERED: Color = Color::srgb(0.30, 0.30, 0.38);
// Build buttons get a cooler tint so they stay distinct from train buttons on an
// entity that can do both.
const BUILD_NORMAL: Color = Color::srgb(0.16, 0.22, 0.30);
const BUILD_HOVERED: Color = Color::srgb(0.24, 0.32, 0.44);
// Skill buttons get a warm violet tint so abilities read apart from train/build.
const SKILL_NORMAL: Color = Color::srgb(0.26, 0.18, 0.30);
const SKILL_HOVERED: Color = Color::srgb(0.38, 0.26, 0.44);
// Research buttons get a teal tint so upgrades read apart from everything else.
const RESEARCH_NORMAL: Color = Color::srgb(0.14, 0.28, 0.26);
const RESEARCH_HOVERED: Color = Color::srgb(0.20, 0.40, 0.38);
/// A card button whose action the executor would refuse right now:
/// requirements unmet, the research done or under way, nothing to call off.
pub const CARD_DISABLED: Color = Color::srgb(0.12, 0.12, 0.13);
// The supply readout turns red the moment there is no headroom left.
const SUPPLY_NORMAL: Color = Color::srgb(0.85, 0.9, 0.85);
const SUPPLY_BLOCKED: Color = Color::srgb(1.0, 0.35, 0.3);

#[derive(Component)]
pub struct ResourceText;

/// The supply readout, red while training is supply-blocked.
#[derive(Component)]
pub struct SupplyText;

#[derive(Component)]
pub struct HelpText;

#[derive(Component)]
pub struct SelectionText;

#[derive(Component)]
pub struct GameOverText;

/// Marks the per-player tallies shown beside the game-over banner.
#[derive(Component)]
pub struct FinalStatsText;

#[derive(Component)]
pub struct SpectatorText;

#[derive(Component)]
pub struct RosterText;

/// The scenario objectives checklist, shown only during a scripted mission.
#[derive(Component)]
pub struct ObjectivesText;

/// A line shown during replay playback (its end, or a determinism mismatch).
#[derive(Component)]
pub struct ReplayNote;

/// The button that returns to the main menu.
#[derive(Component)]
pub struct LeaveButton;

/// The command-card container; train buttons for the leading producer are its children.
#[derive(Component)]
pub struct CommandCard;

/// The line above the command card that says what the hovered button costs,
/// or, for a grayed one, why it is grayed and what would light it.
#[derive(Component)]
pub struct CardHint;

/// A command-card button that trains an entity type on the leading producer.
#[derive(Component)]
pub struct TrainButton {
    /// The entity type this button trains.
    type_name: String,
}

/// A command-card button that arms placing a unit the leading warper, or
/// another selected warper of its type, warps in.
#[derive(Component)]
pub struct WarpButton {
    /// The entity type this button warps in.
    type_name: String,
}

/// A command-card button that starts placing a building with the leading builder.
#[derive(Component)]
pub struct BuildButton {
    /// The building type this button starts placing.
    type_name: String,
}

/// A command-card button that starts a research on the leading researcher.
#[derive(Component)]
pub struct ResearchButton {
    /// The research this button starts.
    research: ResearchId,
}

/// A command-card button that starts one of the selection's declared
/// transitions.
#[derive(Component)]
pub struct MorphButton {
    /// The type the button changes into.
    type_name: String,
}

/// A command-card button that tears down the leading entity while it rises: a
/// founded site, or a unit warping in.
#[derive(Component)]
pub struct CancelBuildButton;

/// A command-card button that calls off the change of form the leading entity
/// is under.
#[derive(Component)]
pub struct CancelMorphButton;

/// A command-card button that drops the unit the leading trainer is producing.
#[derive(Component)]
pub struct CancelTrainButton;

/// A command-card button that calls off the topic the leading researcher works.
#[derive(Component)]
pub struct CancelResearchButton;

/// Replaces the selection with every living broodling the local player has.
#[derive(Component)]
pub struct SelectBroodButton;

/// A command-card button that casts a skill on the selection.
#[derive(Component)]
pub struct PlayerSkillButton {
    /// The player-cast skill this button casts.
    skill: SkillId,
}

/// A command-card button that casts a skill on the selection.
#[derive(Component)]
pub struct SkillButton {
    /// The skill this button casts.
    skill: SkillId,
}

/// Whether a gated command-card button acts on a click, as the last
/// availability pass judged it.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardGate {
    /// Lit: a click issues what the button does.
    Open,
    /// Grayed: a click does nothing.
    Shut,
}

/// A command-card button that lets out the leading holder's passengers.
#[derive(Component)]
pub struct UnloadButton {
    /// `false` unloads in place; `true` arms a click that names the
    /// destination.
    at_point: bool,
}

/// A command-card button that arms a click naming the unit the leading
/// holder takes in.
#[derive(Component)]
pub struct LoadButton;

/// The control-group roster container; a chip per non-empty group is a child.
#[derive(Component)]
pub struct GroupRoster;

/// A roster chip that recalls a control group when clicked.
#[derive(Component)]
pub struct GroupButton {
    /// The control group this chip recalls.
    group: u8,
}

/// Spawns the HUD text nodes.
pub fn setup_hud(mut commands: Commands, registry: Res<ContentRegistry>) {
    // The player-cast rallying call: one persistent button atop the bottom-left
    // control cluster (help line, command card, group roster), clear of the
    // leave button in the opposite corner.
    if let Some(war_drums) = registry.skill("war_drums") {
        commands
            .spawn((
                InGameUi,
                Node {
                    position_type: PositionType::Absolute,
                    bottom: Val::Px(140.0),
                    left: Val::Px(10.0),
                    ..default()
                },
            ))
            .with_children(|parent| {
                parent.spawn((
                    PlayerSkillButton { skill: war_drums },
                    card_button(&pretty_name("war_drums"), SKILL_NORMAL),
                ));
            });
    }

    commands.spawn((
        InGameUi,
        ResourceText,
        Text::new("Gold: 0   Wood: 0"),
        TextFont {
            font_size: 22.0,
            ..default()
        },
        TextColor(Color::srgb(1.0, 0.95, 0.6)),
        Node {
            position_type: PositionType::Absolute,
            top: Val::Px(8.0),
            left: Val::Px(10.0),
            ..default()
        },
    ));
    commands.spawn((
        InGameUi,
        SupplyText,
        Text::new("Supply: 0/0"),
        TextFont {
            font_size: 18.0,
            ..default()
        },
        TextColor(SUPPLY_NORMAL),
        Node {
            position_type: PositionType::Absolute,
            top: Val::Px(34.0),
            left: Val::Px(10.0),
            ..default()
        },
    ));
    commands.spawn((
        InGameUi,
        HelpText,
        Text::new(""),
        TextFont {
            font_size: 15.0,
            ..default()
        },
        TextColor(Color::srgb(0.85, 0.9, 0.85)),
        Node {
            position_type: PositionType::Absolute,
            bottom: Val::Px(8.0),
            left: Val::Px(10.0),
            // Ends clear of the Leave button in the bottom-right, so the line
            // wraps instead of running underneath it on a narrow window.
            right: Val::Px(120.0),
            ..default()
        },
    ));
    commands.spawn((
        InGameUi,
        SelectionText,
        Text::new(""),
        TextFont {
            font_size: 18.0,
            ..default()
        },
        TextColor(Color::srgb(0.9, 0.95, 1.0)),
        // Each line set against the right edge, so a line that changes length
        // moves nothing else.
        TextLayout::new_with_justify(Justify::Right),
        Node {
            position_type: PositionType::Absolute,
            top: Val::Px(8.0),
            right: Val::Px(10.0),
            ..default()
        },
    ));
    // Scenario objectives, top-left — dropped well below the resource bar and
    // debug readout so the checklist reads as its own block. Empty (and invisible)
    // outside a scripted mission.
    commands.spawn((
        InGameUi,
        ObjectivesText,
        Text::new(""),
        TextFont {
            font_size: 17.0,
            ..default()
        },
        TextColor(Color::srgb(0.9, 0.95, 0.85)),
        Node {
            position_type: PositionType::Absolute,
            top: Val::Px(130.0),
            left: Val::Px(10.0),
            ..default()
        },
    ));
    // A centered banner shown only once the game ends.
    commands.spawn((
        InGameUi,
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            top: Val::Percent(40.0),
            justify_content: JustifyContent::Center,
            ..default()
        },
        children![(
            GameOverText,
            Text::new(""),
            TextFont {
                font_size: 64.0,
                ..default()
            },
            TextColor(Color::srgb(1.0, 0.95, 0.7)),
        )],
    ));
    // What each player did, under the banner and shown with it.
    commands.spawn((
        InGameUi,
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            top: Val::Percent(50.0),
            justify_content: JustifyContent::Center,
            ..default()
        },
        children![(
            FinalStatsText,
            Text::new(""),
            TextFont {
                font_size: 15.0,
                ..default()
            },
            TextColor(Color::srgb(0.85, 0.88, 0.9)),
        )],
    ));
    // The standing note that this node only watches: an observer from the
    // start, or a defeated player spectating on. Top-center, clear of the
    // resource bar; empty while the local player still plays.
    commands.spawn((
        InGameUi,
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            // Its own band: under the resource/supply lines (top 8 and 34)
            // and the debug readout (top 60), aligned with neither.
            top: Val::Px(84.0),
            justify_content: JustifyContent::Center,
            ..default()
        },
        children![(
            SpectatorText,
            Text::new(""),
            TextFont {
                font_size: 22.0,
                ..default()
            },
            TextColor(Color::srgb(0.95, 0.85, 0.6)),
        )],
    ));
    // Who is in the match and how they stand — the spectator's map of whom
    // they are watching, and every player's glance at the field.
    commands.spawn((
        InGameUi,
        RosterText,
        Text::new(""),
        TextFont {
            font_size: 15.0,
            ..default()
        },
        TextColor(Color::srgb(0.75, 0.8, 0.85)),
        Node {
            position_type: PositionType::Absolute,
            top: Val::Percent(30.0),
            right: Val::Px(12.0),
            ..default()
        },
    ));
    // A note shown during replay playback, below the game-over banner.
    commands.spawn((
        InGameUi,
        ReplayNote,
        Text::new(""),
        TextFont {
            font_size: 20.0,
            ..default()
        },
        TextColor(Color::srgb(0.85, 0.9, 1.0)),
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            top: Val::Percent(52.0),
            justify_content: JustifyContent::Center,
            ..default()
        },
    ));
    // Control-group roster: a chip per non-empty group, stacked just above the
    // command card so all unit-control UI sits together in the bottom-left, clear
    // of the resource bar, debug readout, and objectives.
    commands.spawn((
        InGameUi,
        GroupRoster,
        Node {
            position_type: PositionType::Absolute,
            bottom: Val::Px(106.0),
            left: Val::Px(10.0),
            column_gap: Val::Px(6.0),
            ..default()
        },
    ));
    // Command card: train/build buttons for the selected producer, sitting
    // clear above the help line — two rows of hint plus one wrapped row on a
    // narrow window — so the hint never runs into the buttons.
    commands.spawn((
        InGameUi,
        CommandCard,
        Node {
            position_type: PositionType::Absolute,
            bottom: Val::Px(72.0),
            left: Val::Px(10.0),
            column_gap: Val::Px(6.0),
            ..default()
        },
    ));
    // What the hovered card button costs, or why a grayed one is grayed: the
    // top of the bottom-left cluster, above the War Drums button (140 to 174),
    // so it covers nothing.
    commands.spawn((
        InGameUi,
        CardHint,
        Text::new(""),
        TextFont {
            font_size: 14.0,
            ..default()
        },
        TextColor(Color::srgb(0.95, 0.85, 0.55)),
        Node {
            position_type: PositionType::Absolute,
            bottom: Val::Px(180.0),
            left: Val::Px(10.0),
            ..default()
        },
    ));
    // Returns to the main menu.
    commands.spawn((
        InGameUi,
        LeaveButton,
        Button,
        Node {
            position_type: PositionType::Absolute,
            bottom: Val::Px(8.0),
            right: Val::Px(12.0),
            width: Val::Px(96.0),
            height: Val::Px(34.0),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            ..default()
        },
        BackgroundColor(BUTTON_NORMAL),
        children![(
            Text::new("Leave"),
            TextFont {
                font_size: 18.0,
                ..default()
            },
            TextColor(Color::srgb(0.9, 0.9, 0.95)),
        )],
    ));
}

/// Highlights the Leave button and returns to the menu when it is pressed.
pub fn leave_button(
    mut buttons: Query<
        (&Interaction, &mut BackgroundColor),
        (Changed<Interaction>, With<LeaveButton>),
    >,
    mut next: ResMut<NextState<GameState>>,
) {
    for (interaction, mut color) in &mut buttons {
        match interaction {
            Interaction::Pressed => next.set(GameState::Menu),
            Interaction::Hovered => *color = BackgroundColor(BUTTON_HOVERED),
            Interaction::None => *color = BackgroundColor(BUTTON_NORMAL),
        }
    }
}

/// Shows replay-playback status: nothing during a live game, an "ended" note once
/// playback freezes, or a divergence warning if a recorded checksum failed. A
/// paused or rescaled game says so too, whichever it is.
pub fn update_replay_note(
    playback: Option<Res<ReplayPlayback>>,
    session: Res<GameSession>,
    mut text: Query<&mut Text, With<ReplayNote>>,
) {
    // The speed named is the session's own, so a change a peer made — which never
    // touched this node's keys — reads the same as one made here.
    let speed = SpeedStep::of(session.speed());
    let message = match playback {
        Some(playback) if playback.mismatch().is_some() => {
            format!("Replay diverged at tick {}", playback.mismatch().unwrap())
        }
        Some(playback) if playback.is_done() => String::from("Replay ended"),
        _ if session.is_paused() => String::from("Paused"),
        _ if speed != SpeedStep::Normal => format!("Speed: {}", speed.label()),
        _ => String::new(),
    };

    // Written only on change: the paused and rescaled notes stand for minutes at
    // a time, and rewriting the text re-shapes it every frame.
    if let Ok(mut text) = text.single_mut()
        && **text != message
    {
        **text = message;
    }
}

/// Updates the resource bar from the local player's stockpile.
pub fn update_resources(
    resources: Res<PlayerResources>,
    session: Res<GameSession>,
    mut text: Query<&mut Text, With<ResourceText>>,
) {
    let Ok(mut text) = text.single_mut() else {
        return;
    };
    // A watcher has no stockpile to read out.
    **text = match session.local_player() {
        None => String::new(),
        Some(player) => format!(
            "Gold: {}   Wood: {}",
            resources.amount(player, "gold"),
            resources.amount(player, "wood"),
        ),
    };
}

/// Updates the supply readout with the local player's used/provided totals,
/// turning it red while there is no headroom left (run in `Update`).
///
/// Exclusive, because the derived totals read entities and resources across the
/// whole world.
pub fn update_supply(world: &mut World) {
    // A watcher has no supply of its own to read out — the line is cleared
    // outright, or the element's spawn-time placeholder would linger.
    let readout = world
        .resource::<GameSession>()
        .local_player()
        .map(|player| {
            let displayed = supply::displayed(world, player);
            (
                format!("Supply: {}/{}", displayed.used, displayed.provided),
                displayed.used >= displayed.provided,
            )
        });

    let mut query = world.query_filtered::<(&mut Text, &mut TextColor), With<SupplyText>>();
    let Ok((mut text, mut color)) = query.single_mut(world) else {
        return;
    };
    match readout {
        Some((line, blocked)) => {
            **text = line;
            *color = TextColor(if blocked {
                SUPPLY_BLOCKED
            } else {
                SUPPLY_NORMAL
            });
        }
        None => text.clear(),
    }
}

/// Updates the context line with the selection's train/build options. The
/// options only appear for the local player's own producers — a selected
/// enemy building shows what it is, not orders it would refuse.
pub fn update_help(
    session: Res<GameSession>,
    selection: Res<Selection>,
    registry: Res<ContentRegistry>,
    producers: Query<(&EntityInfoComponent, Option<&OwnerComponent>)>,
    mut text: Query<&mut Text, With<HelpText>>,
) {
    let mut message = String::from(
        "LMB select (Shift add, dbl-click all of type) | RMB move/harvest/attack | A/R/G/T/B/Q orders | X stance | 1-0 groups (Ctrl set)\nMinimap: LMB look (drag pans), RMB order | V reveal | P pause | -/= speed | . step | ] seek | M sound | F1 debug | F2 spawn | F3 layer",
    );

    if let Some(local) = session.local_player()
        && let Some(&id) = selection.get(local).first()
        && let Some((info, _)) = producers.iter().find(|(info, owner)| {
            info.id() == id && owner.is_some_and(|owner| owner.player() == local)
        })
    {
        let def = registry.def(info.type_id());
        if def.trainer.is_some() {
            message =
                String::from("Train: Click a command-card button | RMB set rally (on self clears)");
        }
        if def.breeder.is_some() {
            message =
                String::from("Brood: Click to select every larva | RMB set rally (on self clears)");
        }
        if !def.morphs.is_empty() {
            message = String::from("Change: Click a command-card button");
        }
        if def.holder.is_some() {
            message = String::from(
                "Load: Click a unit to take in | Unload: Let everyone out (Unload to: Click where)",
            );
        }
        if def.builder.is_some() {
            message = String::from("Build: Click a command-card button | Click the map to place");
        }
        if !def.skills.is_empty() {
            message = String::from("Skill: Click a command-card button");
        }
    }

    if let Ok(mut text) = text.single_mut() {
        **text = message;
    }
}

/// Shows details about the current selection: name, health, and resource amounts
/// for the single selected entity, or a count when several are selected.
pub fn update_selection(world: &mut World) {
    let mut entities = world.query::<(
        Entity,
        &EntityInfoComponent,
        Option<&OwnerComponent>,
        &PoolsComponent,
        Option<&StatsComponent>,
        Option<&ResourceCarrierComponent>,
        Option<&ResourceSourceComponent>,
        Option<&StanceComponent>,
        Option<&BuffsComponent>,
        Has<ConcealedComponent>,
        Option<&Sighted>,
    )>();
    let world_ref: &World = world;
    let session = world_ref.resource::<GameSession>();
    let watch = world_ref.resource::<render::ObserverPerspective>();
    let selection = world_ref.resource::<Selection>();
    let registry = world_ref.resource::<ContentRegistry>();
    let inspected = world_ref.resource::<Inspected>();
    // A playing node's panel shows its live selection; a watching one's —
    // by role, or a player whose defeat took effect — shows what it picked
    // to look at. One slice either way, so the readout below serves both.
    let selected: &[SimulationId] = match session.local_role() {
        LocalRole::Player(local) if session.is_player_live(local) => selection.get(local),
        LocalRole::Player(_) | LocalRole::Observer => &inspected.0,
    };
    let message = match selected {
        [] => String::new(),
        [id] => entities
            .iter(world_ref)
            .find(|(_, info, ..)| info.id() == *id)
            .map(
                |(
                    entity,
                    info,
                    owner,
                    pools,
                    stats,
                    carrier,
                    source,
                    stance,
                    buffs,
                    concealed,
                    sighted,
                )| {
                    let def = registry.def(info.type_id());
                    let health = pools.current(PoolId::HEALTH);
                    let energy = pools.current(PoolId::ENERGY);
                    // The simulation id rides along with the name: it is the
                    // handle a replay, a log line, or a forensics run names the
                    // same entity by, so a report can point at one unit rather
                    // than describe it.
                    let title = format!("{} #{}", pretty_name(info.type_name()), info.id().0);
                    // A side knows its own wherever they are: a worker down a
                    // mine or inside the site it raises is off the map, which
                    // carries no sighting even for the player who owns it.
                    // What the side does not own keeps its name and nothing
                    // live once the perspective stops making it out — a pick
                    // that cloaked, or walked into fog.
                    let own = match (render::viewed_player(session, watch), owner) {
                        (Some(watched), Some(owner)) => owner.player() == watched,
                        (Some(_), None) | (None, _) => false,
                    };
                    if !own && !render::stamped(sighted).is_seen() {
                        return format!("{title}\nOut of sight");
                    }
                    // One line each: its vitals, where it stands and what it
                    // does there, and what it is under, so a reading that
                    // changes moves only its own line.
                    let mut vitals = Vec::new();
                    let mut standing = Vec::new();
                    let mut state = Vec::new();
                    // The effective ceiling, so a modifier that moves max health shows in
                    // the denominator instead of leaving the reading out of step with it.
                    let max_health = stats
                        .and_then(|stats| stats.effective(EntityStatId::MAX_HEALTH))
                        .or_else(|| def.base_stat(EntityStatId::MAX_HEALTH));
                    if let (Some(health), Some(max_health)) = (health, max_health) {
                        vitals.push(format!(
                            "Health: {}/{}",
                            pools::displayed_health(health),
                            max_health.to_num::<u32>()
                        ));
                    }
                    let max_energy = stats
                        .and_then(|stats| stats.effective(EntityStatId::MAX_ENERGY))
                        .or_else(|| def.base_stat(EntityStatId::MAX_ENERGY));
                    if let (Some(energy), Some(max_energy)) = (energy, max_energy) {
                        vitals.push(format!(
                            "Energy: {}/{}",
                            pools::displayed_energy(energy),
                            max_energy.to_num::<u32>()
                        ));
                    }
                    // Effective values, so an upgrade or a running buff shows
                    // in the reading the moment it lands.
                    if let Some(damage) = stats
                        .and_then(|stats| stats.effective(EntityStatId::DAMAGE))
                        .or_else(|| def.base_stat(EntityStatId::DAMAGE))
                    {
                        vitals.push(format!("Attack: {}", damage.to_num::<u32>()));
                    }
                    if let Some(speed) = stats
                        .and_then(|stats| stats.effective(EntityStatId::SPEED))
                        .or_else(|| def.base_stat(EntityStatId::SPEED))
                    {
                        vitals.push(format!("Speed: {:.2}", speed.to_num::<f32>()));
                    }
                    // The ground under it; terrain is map knowledge every side has.
                    if world_ref.entity(entity).contains::<LocationComponent>() {
                        let under = entity_def::terrains_under(world_ref, entity);
                        let names: Vec<String> = registry
                            .terrains()
                            .filter(|&(_, terrain)| under.meets(terrain.into()))
                            .map(|(name, _)| pretty_name(name))
                            .collect();
                        standing.push(format!("Terrain: {}", names.join(", ")));
                    }
                    if let Some(carrier) = carrier
                        && let Some(kind) = &carrier.kind
                    {
                        standing.push(format!(
                            "Carrying: {} {}",
                            carrier.amount,
                            pretty_name(kind)
                        ));
                    }
                    if let (Some(source), Some(source_def)) = (source, def.resource_source.as_ref())
                    {
                        standing.push(format!(
                            "Left: {} {}",
                            source.amount,
                            pretty_name(source_def.kind())
                        ));
                    }
                    if let Some(StanceComponent(stance)) = stance {
                        standing.push(format!(
                            "Stance: {}",
                            capitalized(&stance.name().replace('_', " "))
                        ));
                    }
                    // Not operating, as the simulation judges it, and hidden
                    // from enemies.
                    let mut status = Vec::new();
                    match entity_def::operation(world_ref, entity) {
                        Operation::Rising => status.push(rising_words(world_ref, entity)),
                        Operation::Disabled(_) => status.push("disabled"),
                        Operation::Stranded => status.push("waiting for room"),
                        Operation::Operating => {}
                    }
                    if concealed {
                        status.push("concealed");
                    }
                    if !status.is_empty() {
                        let status: Vec<String> = status.into_iter().map(capitalized).collect();
                        state.push(format!("Status: {}", status.join(", ")));
                    }
                    if let Some(buffs) = buffs
                        && !buffs.is_empty()
                    {
                        let names: Vec<String> = buffs
                            .active()
                            .map(|(id, stacks)| {
                                let name =
                                    pretty_name(registry.entity_buff_name(id).unwrap_or("buff"));
                                if stacks > 1 {
                                    format!("{name} x{stacks}")
                                } else {
                                    name
                                }
                            })
                            .collect();
                        state.push(format!("Buffs: {}", names.join(", ")));
                    }
                    std::iter::once(title)
                        .chain(
                            [vitals, standing, state]
                                .into_iter()
                                .filter(|line| !line.is_empty())
                                .map(|line| line.join(" | ")),
                        )
                        .collect::<Vec<_>>()
                        .join("\n")
                },
            )
            .unwrap_or_default(),
        many => format!("{} units selected", many.len()),
    };

    let mut text = world.query_filtered::<&mut Text, With<SelectionText>>();
    if let Ok(mut text) = text.single_mut(world) {
        **text = message;
    }
}

/// Refreshes the scenario objectives checklist. Blank outside a scripted
/// mission, so an ordinary game shows nothing.
pub fn update_objectives(
    objectives: Option<Res<ScenarioObjectives>>,
    mut text: Query<&mut Text, With<ObjectivesText>>,
) {
    let Ok(mut text) = text.single_mut() else {
        return;
    };
    let message = match objectives {
        Some(objectives) if !objectives.0.is_empty() => {
            let mut lines = vec![String::from("Objectives:")];
            lines.extend(objectives.0.iter().map(|objective| {
                format!(
                    "[{}] {}",
                    if objective.done { "x" } else { " " },
                    objective.label
                )
            }));
            lines.join("\n")
        }
        _ => String::new(),
    };
    **text = message;
}

/// Shows the standing can't-play note while the local player is a spectator:
/// "Observing" for an observer seat; for an eliminated player, defeat wording
/// only once its whole side is out — eliminated alone, it watches allies who
/// may still win for it. Cleared once the game ends — the verdict banner
/// takes over.
pub fn update_spectator_note(
    session: Res<GameSession>,
    watch: Res<render::ObserverPerspective>,
    mut text: Query<&mut Text, With<SpectatorText>>,
) {
    let message = if session.result().is_some() {
        // The verdict banner has taken over.
        String::new()
    } else {
        match session.local_role() {
            // This node watches by role, through whichever perspective it
            // flipped to — a side's view, named by its team when it has one.
            LocalRole::Observer => match watch.0 {
                None => "Observing - everything (Tab: Next view)".to_string(),
                Some(side) => match session.slot(side).and_then(|slot| slot.team()) {
                    Some(team) => format!("Observing - team {team}'s view (Tab: Next view)"),
                    None => format!("Observing - player {side}'s view (Tab: Next view)"),
                },
            },
            // A player watching is one whose elimination has taken effect —
            // called a defeat only once no ally plays on, since a side still
            // standing can still win for it. A playing player gets no note —
            // and neither does a dropped one, whose ending (`Aborted`) is the
            // network layer's to announce.
            LocalRole::Player(local) if session.is_player_eliminated(local) => {
                let side_plays_on = session.player_slots().any(|slot| {
                    session.relation(Some(local), Some(slot.id())).is_friendly()
                        && session.is_player_live(slot.id())
                });
                if side_plays_on {
                    "Eliminated - spectating (your side plays on)".to_string()
                } else {
                    "Defeat - spectating".to_string()
                }
            }
            LocalRole::Player(_) => String::new(),
        }
    };
    if let Ok(mut text) = text.single_mut() {
        **text = message;
    }
}

/// Refreshes the player roster: every seat in the match and how it stands.
/// The environment's combatants are scenery, not participants, so they stay
/// off the list.
pub fn update_roster(session: Res<GameSession>, mut text: Query<&mut Text, With<RosterText>>) {
    let Ok(mut text) = text.single_mut() else {
        return;
    };
    let local = session.local_player();
    let lines: Vec<String> = session
        .occupied_slots()
        .filter(|slot| slot.participation() != Some(Participation::Environment))
        .map(|slot| {
            let id = slot.id();
            let team = slot
                .team()
                .map_or(String::new(), |team| format!(" [T{team}]"));
            let standing = if session.is_player_dropped(id) {
                "Left"
            } else if session.is_player_eliminated(id) {
                "Eliminated"
            } else {
                "Playing"
            };
            let you = if Some(id) == local { " (you)" } else { "" };
            format!("P{id}{team}: {standing}{you}")
        })
        .collect();
    **text = lines.join("\n");
}

/// Shows a Victory/Defeat/Draw banner once the session has finished.
pub fn update_game_over(session: Res<GameSession>, mut text: Query<&mut Text, With<GameOverText>>) {
    let message = match session.result() {
        None => "",
        Some(GameResult::Draw) => "Draw",
        Some(GameResult::Desynchronization { .. }) => "Desynchronization!",
        Some(GameResult::Aborted) => "Aborted",
        Some(GameResult::Defeat) => "Defeat",
        // Victory for the winning side; every other player sees a defeat —
        // and a watcher, on nobody's side, sees the verdict itself.
        Some(GameResult::Victory { winner }) => match session.local_player() {
            None => {
                return if let Ok(mut text) = text.single_mut() {
                    **text = match winner {
                        Winner::Team(team) => format!("Team {team} wins"),
                        Winner::Player(player) => format!("Player {player} wins"),
                    };
                };
            }
            Some(local) if session.is_winner(local, winner) => "Victory!",
            Some(_) => "Defeat",
        },
    };

    if let Ok(mut text) = text.single_mut() {
        **text = message.to_string();
    }
}

/// Fills in what each seated player did, once the session has finished — every
/// player's, not only the local one; free seats and environment combatants get
/// no row. Empty while a game is still running.
///
/// The report is rebuilt only when it can have changed — the first frame after
/// the result lands, and any frame the tallies still move (a defeated player
/// spectating a game that plays on) — and written only when it differs.
pub fn update_final_statistics(
    session: Res<GameSession>,
    statistics: Res<Statistics>,
    mut text: Query<&mut Text, With<FinalStatsText>>,
) {
    let Ok(mut text) = text.single_mut() else {
        return;
    };
    if session.result().is_none() {
        if !text.is_empty() {
            **text = String::new();
        }
        return;
    }
    if !text.is_empty() && !statistics.is_changed() {
        return;
    }

    let local = session.local_player();
    let lines: Vec<String> = session
        .slots()
        .iter()
        .filter(|slot| matches!(slot.participation(), Some(Participation::Player)))
        .map(|slot| {
            let id = slot.id();
            let tally = statistics.player(id);
            let you = if Some(id) == local { " (you)" } else { "" };
            // Per-type counts summed for the headline: the engine keeps the
            // breakdown, and what it is worth is the game's business.
            let produced: u32 = tally.produced_types().map(|(_, count)| count).sum();
            let lost: u32 = tally.lost_types().map(|(_, count)| count).sum();
            let killed: u32 = tally.killed_types().map(|(_, count)| count).sum();
            format!(
                "P{id}{you}: Built {produced}, lost {lost}, killed {killed}, \
                 damage {dealt}/{taken}, research {research}, skills {skills}\n\
                 {spacer}{economy}",
                dealt = tally.damage_dealt().to_num::<u32>(),
                taken = tally.damage_taken().to_num::<u32>(),
                research = tally.research_completed(),
                skills = tally.skills_cast(),
                spacer = " ".repeat(4),
                economy = economy_line(tally),
            )
        })
        .collect();
    let report = lines.join("\n");
    if **text != report {
        **text = report;
    }
}

/// One player's resource flow, by kind: what came in, what went out, and what
/// came back. Kinds with no movement at all are left out.
fn economy_line(tally: &PlayerTally) -> String {
    let mut kinds: BTreeSet<&str> = BTreeSet::new();
    kinds.extend(tally.gathered_kinds().map(|(kind, _)| kind));
    kinds.extend(tally.spent_kinds().map(|(kind, _)| kind));
    kinds.extend(tally.refunded_kinds().map(|(kind, _)| kind));
    if kinds.is_empty() {
        return "No economy".to_string();
    }
    kinds
        .into_iter()
        .map(|kind| {
            let refunded = tally.refunded(kind);
            let back = if refunded > 0 {
                format!(" (back {refunded})")
            } else {
                String::new()
            };
            format!(
                "{} +{gathered}/-{spent}{back}",
                pretty_name(kind),
                gathered = tally.gathered(kind),
                spent = tally.spent(kind),
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// The shared visual bundle for a command-card button labelled `label`, tinted
/// with its resting `base` colour.
fn card_button(label: &str, base: Color) -> impl Bundle {
    (
        Button,
        Node {
            padding: UiRect::axes(Val::Px(10.0), Val::Px(6.0)),
            ..default()
        },
        BackgroundColor(base),
        children![(
            Text::new(label.to_string()),
            TextFont {
                font_size: 15.0,
                ..default()
            },
            TextColor(Color::srgb(0.9, 0.9, 0.95)),
        )],
    )
}

/// Rebuilds the command card whenever what it would show changes: the leading
/// selection, the leading entity's own type or owner, the leading entity
/// having risen, or the first and last broodling the player has.
pub fn update_command_card(
    session: Res<GameSession>,
    leading: Res<Leading>,
    registry: Res<ContentRegistry>,
    changed: Query<&EntityInfoComponent, Changed<EntityInfoComponent>>,
    owned: Query<&EntityInfoComponent, Changed<OwnerComponent>>,
    entities: Query<(
        &EntityInfoComponent,
        Option<&MorphComponent>,
        Option<&OwnerComponent>,
    )>,
    rising: Query<(&EntityInfoComponent, &OwnerComponent, &RisingComponent)>,
    broodlings: Broodlings,
    brood_button: Query<(), With<SelectBroodButton>>,
    morph_button: Query<(), With<CancelMorphButton>>,
    mut finished: RemovedComponents<RisingComponent>,
    card: Query<Entity, With<CommandCard>>,
    buttons: Query<
        Entity,
        Or<(
            With<TrainButton>,
            With<WarpButton>,
            With<BuildButton>,
            With<ResearchButton>,
            With<SkillButton>,
            With<UnloadButton>,
            With<LoadButton>,
            With<MorphButton>,
            With<CancelBuildButton>,
            With<CancelMorphButton>,
            With<CancelTrainButton>,
            With<CancelResearchButton>,
            With<SelectBroodButton>,
        )>,
    >,
    mut commands: Commands,
) {
    // A spectator commands nothing, so it gets no command card at all; the
    // buttons of the seat it played before its defeat despawn here too.
    if !session.local_plays() {
        for button in &buttons {
            commands.entity(button).despawn();
        }
        return;
    }
    let leading_type_changed = leading
        .0
        .is_some_and(|id| changed.iter().any(|info| info.id() == id));
    let leading_owner_changed = leading
        .0
        .is_some_and(|id| owned.iter().any(|info| info.id() == id));
    let leading_risen = leading.0.is_some_and(|id| {
        finished
            .read()
            .any(|entity| entities.get(entity).is_ok_and(|(info, ..)| info.id() == id))
    });
    // A hall's card offers the player's whole brood once there is one — a
    // hall being a breeding form, or one changing form from a breeding form;
    // the button comes and goes with the first and last broodling of any
    // kind, and only then — a breeder's timer changes its component every
    // tick, which is no reason to rebuild.
    let leading_breeds = leading.0.is_some_and(|id| {
        entities.iter().any(|(info, morph, _)| {
            info.id() == id
                && (registry.def(info.type_id()).breeder.is_some()
                    || morph.is_some_and(|morph| {
                        morph.is_under_way() && registry.def(morph.from).breeder.is_some()
                    }))
        })
    });
    let has_brood = leading_breeds
        && session
            .local_player()
            .is_some_and(|local| !own_broodlings(local, &registry, &broodlings).is_empty());
    let brood_button_stale = has_brood == brood_button.is_empty();
    // A change of form comes and goes without the type always changing with
    // it — one worn through an interim form changes the type twice, one worn
    // in place not at all — so the card watches the change itself.
    let changing = session.local_player().is_some_and(|local| {
        leading.0.is_some_and(|id| {
            entities.iter().any(|(info, morph, owner)| {
                info.id() == id
                    && morph.is_some_and(|morph| morph.is_under_way())
                    && owner.is_some_and(|owner| owner.player() == local)
            })
        })
    });
    let morph_button_stale = changing == morph_button.is_empty();
    if !leading.is_changed()
        && !leading_type_changed
        && !leading_owner_changed
        && !leading_risen
        && !brood_button_stale
        && !morph_button_stale
    {
        return;
    }
    let Ok(card) = card.single() else {
        return;
    };
    for button in &buttons {
        commands.entity(button).despawn();
    }
    let Some(id) = leading.0 else {
        return;
    };
    // The card commands the player's own: an enemy or a neutral picked out to
    // look at shows its stats in the panel and no buttons here, since every
    // command the buttons would give is the simulation's to refuse.
    let Some((def, owner)) = entities
        .iter()
        .find(|(info, ..)| info.id() == id)
        .map(|(info, _, owner)| (registry.def(info.type_id()), owner))
    else {
        return;
    };
    let own = session
        .local_player()
        .is_some_and(|local| owner.is_some_and(|owner| owner.player() == local));
    if !own {
        return;
    }
    let trains = def
        .trainer
        .as_ref()
        .map(|trainer| trainer.trains().map(String::from).collect::<Vec<_>>())
        .unwrap_or_default();
    let warps = def
        .warper
        .as_ref()
        .map(|warper| warper.warps().map(String::from).collect::<Vec<_>>())
        .unwrap_or_default();
    let builds = def
        .builder
        .as_ref()
        .map(|builder| builder.builds().map(String::from).collect::<Vec<_>>())
        .unwrap_or_default();
    let researches: Vec<(ResearchId, String)> = def
        .researcher
        .as_ref()
        .map(|researcher| {
            researcher
                .researches()
                .map(|id| {
                    (
                        id,
                        pretty_name(registry.research_name(id).unwrap_or("research")),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    let skills: Vec<(SkillId, String)> = def
        .skills
        .iter()
        .map(|&id| (id, pretty_name(registry.skill_name(id).unwrap_or("skill"))))
        .collect();
    let trains_any = !trains.is_empty();
    let researches_any = !researches.is_empty();
    let transports = def.can_transport();
    // A gateway takes bodies in where its doors open.
    let lets_in = def
        .gateway()
        .is_some_and(|gateway| gateway.doors().admits_entrance());
    // A gateway lets bodies out where its doors open and what it joins holds.
    let lets_out = def.gateway().is_some_and(|gateway| {
        gateway.doors().admits_exit() && registry.joins_hold(gateway.joins())
    });
    // A summon rising is a cast landed already, and has nothing to cancel.
    let own_cancelable_rise = session.local_player().is_some_and(|local| {
        rising.iter().any(|(info, owner, rising)| {
            let cancelable = match rising.origin {
                RiseOrigin::Founded { .. } | RiseOrigin::Warped { .. } => true,
                RiseOrigin::Summoned { .. } => false,
            };
            cancelable && info.id() == id && owner.player() == local
        })
    });
    let morphs: Vec<String> = def
        .morphs
        .iter()
        .map(|transition| transition.into_type().to_string())
        .collect();

    commands.entity(card).with_children(|parent| {
        for name in trains {
            parent.spawn((
                TrainButton {
                    type_name: name.clone(),
                },
                card_button(&pretty_name(&name), BUTTON_NORMAL),
            ));
        }
        for name in warps {
            parent.spawn((
                WarpButton {
                    type_name: name.clone(),
                },
                card_button(&pretty_name(&name), BUTTON_NORMAL),
            ));
        }
        for name in builds {
            parent.spawn((
                BuildButton {
                    type_name: name.clone(),
                },
                card_button(&pretty_name(&name), BUILD_NORMAL),
            ));
        }
        for (id, label) in researches {
            parent.spawn((
                ResearchButton { research: id },
                card_button(&label, RESEARCH_NORMAL),
            ));
        }
        for (id, label) in skills {
            parent.spawn((SkillButton { skill: id }, card_button(&label, SKILL_NORMAL)));
        }
        for name in morphs {
            parent.spawn((
                card_button(&pretty_name(&name), SKILL_NORMAL),
                MorphButton { type_name: name },
            ));
        }
        if trains_any {
            parent.spawn((CancelTrainButton, card_button("Cancel unit", BUTTON_NORMAL)));
        }
        if researches_any {
            parent.spawn((
                CancelResearchButton,
                card_button("Cancel research", BUTTON_NORMAL),
            ));
        }
        if own_cancelable_rise {
            parent.spawn((CancelBuildButton, card_button("Cancel", BUTTON_NORMAL)));
        }
        if changing {
            parent.spawn((CancelMorphButton, card_button("Cancel", BUTTON_NORMAL)));
        }
        if has_brood {
            parent.spawn((SelectBroodButton, card_button("Brood", BUTTON_NORMAL)));
        }
        if transports || lets_in {
            parent.spawn((LoadButton, card_button("Load", BUTTON_NORMAL)));
        }
        if transports || lets_out {
            parent.spawn((
                UnloadButton { at_point: false },
                card_button("Unload", BUTTON_NORMAL),
            ));
            parent.spawn((
                UnloadButton { at_point: true },
                card_button("Unload to", BUTTON_NORMAL),
            ));
        }
    });
}

/// Trains the button's unit on the leading producer when a train button is clicked.
pub fn train_card_input(
    mut buttons: Query<
        (
            &Interaction,
            &TrainButton,
            &mut BackgroundColor,
            Option<&CardGate>,
        ),
        Changed<Interaction>,
    >,
    leading: Res<Leading>,
    mut pending: ResMut<PendingInput>,
) {
    for (interaction, button, mut color, gate) in &mut buttons {
        match interaction {
            Interaction::Pressed if shut(gate) => {}
            Interaction::Pressed => {
                if let Some(trainer) = leading.0 {
                    pending.push(PlayerCommand::TrainEntity {
                        trainer,
                        type_name: button.type_name.clone(),
                    });
                }
            }
            Interaction::Hovered => *color = BackgroundColor(BUTTON_HOVERED),
            Interaction::None => *color = BackgroundColor(BUTTON_NORMAL),
        }
    }
}

/// Arms placing the unit a warp button names when it is clicked.
pub fn warp_card_input(
    mut buttons: Query<
        (
            &Interaction,
            &WarpButton,
            &mut BackgroundColor,
            Option<&CardGate>,
        ),
        Changed<Interaction>,
    >,
    mut mode: ResMut<InputMode>,
) {
    for (interaction, button, mut color, gate) in &mut buttons {
        match interaction {
            Interaction::Pressed if shut(gate) => {}
            Interaction::Pressed => *mode = InputMode::PlacingWarp(button.type_name.clone()),
            Interaction::Hovered => *color = BackgroundColor(BUTTON_HOVERED),
            Interaction::None => *color = BackgroundColor(BUTTON_NORMAL),
        }
    }
}

/// Arms the take-in click when the load button is clicked.
pub fn load_card_input(
    mut buttons: Query<(&Interaction, Option<&CardGate>), (With<LoadButton>, Changed<Interaction>)>,
    leading: Res<Leading>,
    mut mode: ResMut<InputMode>,
) {
    for (interaction, gate) in &mut buttons {
        if matches!(interaction, Interaction::Pressed) && !shut(gate) && leading.0.is_some() {
            *mode = InputMode::Targeting(TargetedOrder::Load);
        }
    }
}

/// Unloads the leading holder when an unload button is clicked: in place, or
/// — for the at-point button — by arming a click that names the destination.
pub fn unload_card_input(
    mut buttons: Query<(&Interaction, &UnloadButton, Option<&CardGate>), Changed<Interaction>>,
    leading: Res<Leading>,
    mut mode: ResMut<InputMode>,
    mut pending: ResMut<PendingInput>,
) {
    for (interaction, button, gate) in &mut buttons {
        if !matches!(interaction, Interaction::Pressed) || shut(gate) {
            continue;
        }
        let Some(holder) = leading.0 else {
            continue;
        };
        if button.at_point {
            *mode = InputMode::Targeting(TargetedOrder::Unload);
        } else {
            pending.push(PlayerCommand::Unload {
                holder,
                at: None,
                flush: true,
            });
        }
    }
}

/// Changes the selection into the button's type when clicked.
///
/// The whole selection is commanded, not just the leading entity, because a mixed
/// selection reads naturally as "everyone that can, change" — the executor
/// drops whoever cannot.
pub fn morph_card_input(
    mut buttons: Query<
        (
            &Interaction,
            &MorphButton,
            &mut BackgroundColor,
            Option<&CardGate>,
        ),
        Changed<Interaction>,
    >,
    mut pending: ResMut<PendingInput>,
) {
    for (interaction, button, mut color, gate) in &mut buttons {
        match interaction {
            Interaction::Pressed if shut(gate) => {}
            Interaction::Pressed => {
                pending.push(PlayerCommand::Morph {
                    type_name: button.type_name.clone(),
                    flush: true,
                });
            }
            Interaction::Hovered => *color = BackgroundColor(BUTTON_HOVERED),
            Interaction::None => *color = BackgroundColor(SKILL_NORMAL),
        }
    }
}

/// The visible entities a brood may be read from: every one wearing a bred
/// type, or changing form from one.
type Broodlings<'w, 's> = Query<
    'w,
    's,
    (
        &'static EntityInfoComponent,
        &'static OwnerComponent,
        Option<&'static MorphComponent>,
    ),
    Without<HiddenComponent>,
>;

/// The ids of every broodling `player` has — seated, set down, or growing in
/// an egg — in query order, for a command that keeps the order it is given.
fn own_broodlings(
    player: PlayerId,
    registry: &ContentRegistry,
    broodlings: &Broodlings,
) -> Vec<SimulationId> {
    let bred_type = |type_id| registry.def(type_id).broodling.is_some();
    broodlings
        .iter()
        .filter(|(info, owner, morph)| {
            owner.player() == player
                && (bred_type(info.type_id())
                    || morph.is_some_and(|morph| morph.is_under_way() && bred_type(morph.from)))
        })
        .map(|(info, _, _)| info.id())
        .collect()
}

/// Selects every living broodling the local player has, in place of the
/// selection, when the brood button is clicked.
pub fn select_brood_card_input(
    mut buttons: Query<
        (&Interaction, &mut BackgroundColor),
        (With<SelectBroodButton>, Changed<Interaction>),
    >,
    session: Res<GameSession>,
    registry: Res<ContentRegistry>,
    broodlings: Broodlings,
    mut pending: ResMut<PendingInput>,
) {
    for (interaction, mut color) in &mut buttons {
        match interaction {
            Interaction::Pressed => {
                let Some(local) = session.local_player() else {
                    continue;
                };
                let ids = own_broodlings(local, &registry, &broodlings);
                if ids.is_empty() {
                    continue;
                }
                pending.push(PlayerCommand::SelectByIds {
                    ids,
                    mode: SelectMode::Replace,
                });
            }
            Interaction::Hovered => *color = BackgroundColor(BUTTON_HOVERED),
            Interaction::None => *color = BackgroundColor(BUTTON_NORMAL),
        }
    }
}

/// Tears down the leading entity, the player's own and still rising, when the
/// cancel button is clicked; the executor refunds its price to whoever paid
/// it.
pub fn cancel_build_card_input(
    mut buttons: Query<
        (&Interaction, &mut BackgroundColor),
        (With<CancelBuildButton>, Changed<Interaction>),
    >,
    leading: Res<Leading>,
    mut pending: ResMut<PendingInput>,
) {
    for (interaction, mut color) in &mut buttons {
        match interaction {
            Interaction::Pressed => {
                if let Some(site) = leading.0 {
                    pending.push(PlayerCommand::CancelBuild { site });
                }
            }
            Interaction::Hovered => *color = BackgroundColor(BUTTON_HOVERED),
            Interaction::None => *color = BackgroundColor(BUTTON_NORMAL),
        }
    }
}

/// Calls off the change of form the leading entity is under when the cancel
/// button is clicked, as the build cancel tears down its own site. The engine
/// answers on the transition's own terms: a refundable change gives the price
/// back and returns the entity to what it was, and a committed one holds
/// until its window closes.
pub fn cancel_morph_card_input(
    buttons: Query<
        (&Interaction, Option<&CardGate>),
        (With<CancelMorphButton>, Changed<Interaction>),
    >,
    leading: Res<Leading>,
    mut pending: ResMut<PendingInput>,
) {
    for (interaction, gate) in &buttons {
        if matches!(interaction, Interaction::Pressed)
            && !shut(gate)
            && let Some(entity) = leading.0
        {
            pending.push(PlayerCommand::CancelMorph { entity });
        }
    }
}

/// Drops the unit the leading trainer is producing when the cancel button is
/// clicked, refunding its price. Slot 0 is the one in progress; the executor
/// ignores a click on an empty queue.
pub fn cancel_train_card_input(
    buttons: Query<
        (&Interaction, Option<&CardGate>),
        (With<CancelTrainButton>, Changed<Interaction>),
    >,
    leading: Res<Leading>,
    mut pending: ResMut<PendingInput>,
) {
    for (interaction, gate) in &buttons {
        if matches!(interaction, Interaction::Pressed)
            && !shut(gate)
            && let Some(trainer) = leading.0
        {
            pending.push(PlayerCommand::CancelTrain { trainer, slot: 0 });
        }
    }
}

/// Calls off the topic the leading researcher works when the cancel button is
/// clicked, refunding its price. The topic comes from the researcher's own
/// order queue, so a researcher working nothing sends no command.
pub fn cancel_research_card_input(
    buttons: Query<
        (&Interaction, Option<&CardGate>),
        (With<CancelResearchButton>, Changed<Interaction>),
    >,
    researchers: Query<(&EntityInfoComponent, &OrderQueueComponent)>,
    leading: Res<Leading>,
    mut pending: ResMut<PendingInput>,
) {
    for (interaction, gate) in &buttons {
        if matches!(interaction, Interaction::Pressed)
            && !shut(gate)
            && let Some(researcher) = leading.0
            && let Some(research) = researchers
                .iter()
                .filter(|(info, _)| info.id() == researcher)
                .find_map(|(_, queue)| queue.0.iter().find_map(working_topic))
        {
            pending.push(PlayerCommand::CancelResearch {
                researcher,
                research,
            });
        }
    }
}

/// Starts the button's research on the leading researcher when clicked. The
/// executor holds every gate (requirements, completion, the one-per-topic
/// rule), so a click that slips past the greyed-out tint is still refused.
pub fn research_card_input(
    mut buttons: Query<(&Interaction, &ResearchButton, Option<&CardGate>), Changed<Interaction>>,
    leading: Res<Leading>,
    mut pending: ResMut<PendingInput>,
) {
    for (interaction, button, gate) in &mut buttons {
        if matches!(interaction, Interaction::Pressed)
            && !shut(gate)
            && let Some(researcher) = leading.0
        {
            pending.push(PlayerCommand::StartResearch {
                researcher,
                research: button.research,
            });
        }
    }
}

/// What a gated card button does when clicked — the part of it the executor
/// would judge, paired with the tints its kind rests and hovers in.
enum CardAction {
    /// Trains a unit of the type.
    Train(String),
    /// Arms placing a unit of the type the leading warper's candidates warp in.
    Warp(String),
    /// Places a building of the type.
    Build(String),
    /// Starts the research.
    Research(ResearchId),
    /// Casts the skill from the leading entity.
    Skill(SkillId),
    /// Casts the skill as the player.
    PlayerSkill(SkillId),
    /// Changes the selection into the type.
    Morph(String),
    /// Calls off the change of form the leading entity is under.
    CancelMorph,
    /// Drops the unit the leading trainer is producing.
    CancelTrain,
    /// Calls off the topic the leading researcher works.
    CancelResearch,
    /// Arms the click naming the unit the leading holder takes in.
    Load,
    /// Lets the leading holder's passengers out.
    Unload,
}

/// Recolors the gated card buttons from what the executor would currently
/// allow: a train, research or change of form the leading entity may not
/// start now (see [`orders::can_start`]), a skill it may not cast now (see
/// [`cast::judge_issue`]), or any whose requirements are unmet, grays out, as
/// does a research that is done or already under way;
/// a build, whose site is not placed yet, by its requirements, a bound tunnel
/// end and the builder's operation alone. The hovered button's price, or a
/// grayed one's reason, is written to the [`CardHint`] line.
pub fn update_card_availability(world: &mut World) {
    // A watcher has no card to recolor — update_command_card despawned it.
    let Some(player) = world.resource::<GameSession>().local_player() else {
        return;
    };
    let leading = world
        .resource::<Leading>()
        .0
        .and_then(|id| world.resource::<EntityIndex>().interactable(world, id));
    let starts = |world: &World, order: Order| {
        leading.is_some_and(|entity| orders::can_start(world, entity, &order).is_ok())
    };
    // What the start check answered, in words, for the hint line.
    let refused = |world: &World, order: Order| -> Option<String> {
        let entity = leading?;
        orders::can_start(world, entity, &order)
            .err()
            .map(|refusal| refusal_words(world, entity, refusal))
    };
    // A change of form is commanded for the whole selection — the player's own
    // entities in it, as the executor reads it — so the button stands as long
    // as one of them would take it, requirements and all.
    let any_changes_into = |world: &World, type_name: &str| {
        let order = Order::Morph {
            type_name: type_name.to_string(),
        };
        world
            .resource::<Selection>()
            .get(player)
            .iter()
            .filter_map(|&id| world.resource::<EntityIndex>().interactable(world, id))
            .filter(|&entity| entity_def::owner(world, entity) == Some(player))
            .any(|entity| {
                morph::requirements_met(world, player, entity, type_name)
                    && orders::can_start(world, entity, &order).is_ok()
            })
    };
    let operating = |world: &World| {
        leading.is_some_and(|entity| {
            matches!(entity_def::operation(world, entity), Operation::Operating)
        })
    };
    // What the change under way answers a cancel with: a refundable one
    // returns the price, a forfeit one keeps it, and a committed one refuses.
    let calls_off = |world: &World| {
        leading
            .and_then(|entity| world.entity(entity).get::<MorphComponent>())
            .filter(|morph| morph.is_under_way())
            .and_then(|morph| entity_def::morph_terms(world, morph))
            .is_some_and(|transition| match transition.cancel() {
                MorphCancel::Refundable | MorphCancel::Forfeit => true,
                MorphCancel::Committed => false,
            })
    };

    let producing = |world: &World| {
        leading
            .and_then(|entity| world.entity(entity).get::<TrainQueueComponent>())
            .is_some_and(|queue| !queue.0.is_empty())
    };
    let researching = |world: &World| {
        leading
            .and_then(|entity| world.entity(entity).get::<OrderQueueComponent>())
            .is_some_and(|queue| queue.0.iter().any(|entry| working_topic(entry).is_some()))
    };

    let mut buttons: Vec<(Entity, Interaction, CardAction)> = Vec::new();
    let mut query = world.query::<(
        Entity,
        &Interaction,
        Option<&TrainButton>,
        Option<&WarpButton>,
        Option<&BuildButton>,
        Option<&ResearchButton>,
        Option<&SkillButton>,
        Option<&PlayerSkillButton>,
        Option<&MorphButton>,
        Option<&CancelMorphButton>,
        Option<&CancelTrainButton>,
        Option<&CancelResearchButton>,
        Option<&LoadButton>,
        Option<&UnloadButton>,
    )>();
    for (
        entity,
        interaction,
        train,
        warp,
        build,
        research,
        skill,
        player_skill,
        morph,
        cancel_morph,
        cancel_train,
        cancel_research,
        load,
        unload,
    ) in query.iter(world)
    {
        let action = if let Some(button) = train {
            CardAction::Train(button.type_name.clone())
        } else if let Some(button) = warp {
            CardAction::Warp(button.type_name.clone())
        } else if let Some(button) = build {
            CardAction::Build(button.type_name.clone())
        } else if let Some(button) = research {
            CardAction::Research(button.research)
        } else if let Some(button) = skill {
            CardAction::Skill(button.skill)
        } else if let Some(button) = player_skill {
            CardAction::PlayerSkill(button.skill)
        } else if let Some(button) = morph {
            CardAction::Morph(button.type_name.clone())
        } else if cancel_morph.is_some() {
            CardAction::CancelMorph
        } else if cancel_train.is_some() {
            CardAction::CancelTrain
        } else if cancel_research.is_some() {
            CardAction::CancelResearch
        } else if load.is_some() {
            CardAction::Load
        } else if unload.is_some() {
            CardAction::Unload
        } else {
            continue;
        };
        buttons.push((entity, *interaction, action));
    }

    let mut hint: Option<String> = None;
    for (entity, interaction, action) in buttons {
        let type_requirements_met = |world: &World, type_name: &str| {
            world
                .resource::<ContentRegistry>()
                .entity(type_name)
                .is_none_or(|def| requirements::met(world, player, leading, &def.requires))
        };
        let (available, normal, hovered) = match &action {
            CardAction::Train(type_name) => (
                type_requirements_met(world, type_name)
                    && !raising_refused(world, leading, type_name)
                    && starts(world, Order::Train),
                BUTTON_NORMAL,
                BUTTON_HOVERED,
            ),
            // A warp button stands while a warp-in by one of the click's
            // candidates would.
            CardAction::Warp(type_name) => (
                leading.is_some_and(|warper| {
                    input::warp_candidates(world, player, entity_def::simulation_id(world, warper))
                        .into_iter()
                        .any(|candidate| {
                            warp::judge_warper(world, player, candidate, type_name).is_ok()
                        })
                }),
                BUTTON_NORMAL,
                BUTTON_HOVERED,
            ),
            // The site's cell is chosen after the click, and the start check
            // runs on the order placed there.
            CardAction::Build(type_name) => (
                type_requirements_met(world, type_name)
                    && !raising_refused(world, leading, type_name)
                    && operating(world),
                BUILD_NORMAL,
                BUILD_HOVERED,
            ),
            CardAction::Research(research) => {
                let available = !world
                    .resource::<PlayerResearch>()
                    .is_completed(player, *research)
                    && !research_under_way(world, player, *research)
                    && world
                        .resource::<ContentRegistry>()
                        .research_def(*research)
                        .is_none_or(|def| requirements::met(world, player, leading, &def.requires))
                    && starts(
                        world,
                        Order::Research {
                            research: *research,
                        },
                    );
                (available, RESEARCH_NORMAL, RESEARCH_HOVERED)
            }
            // A skill is available when [`cast::judge_issue`] accepts it with
            // no aim picked yet.
            CardAction::Skill(skill) => (
                leading.is_some_and(|entity| {
                    cast::judge_issue(world, player, entity, *skill, Aiming::Unpicked).is_ok()
                }),
                SKILL_NORMAL,
                SKILL_HOVERED,
            ),
            CardAction::PlayerSkill(skill) => (
                // As the executor asks: of the player alone.
                world
                    .resource::<ContentRegistry>()
                    .skill_def(*skill)
                    .is_none_or(|def| requirements::met(world, player, None, &def.requires)),
                SKILL_NORMAL,
                SKILL_HOVERED,
            ),
            CardAction::Morph(type_name) => (
                any_changes_into(world, type_name),
                SKILL_NORMAL,
                SKILL_HOVERED,
            ),
            // A committed change is not the player's to call off while its
            // window stands open, so the button grays out rather than doing
            // nothing when it is clicked.
            CardAction::CancelMorph => (calls_off(world), BUTTON_NORMAL, BUTTON_HOVERED),
            // Nothing queued and nothing under way is nothing to call off.
            CardAction::CancelTrain => (producing(world), BUTTON_NORMAL, BUTTON_HOVERED),
            CardAction::CancelResearch => (researching(world), BUTTON_NORMAL, BUTTON_HOVERED),
            // Whom it takes is picked after the click; the holder only has to
            // be working.
            CardAction::Load => (operating(world), BUTTON_NORMAL, BUTTON_HOVERED),
            CardAction::Unload => (
                starts(world, Order::Unload { at: None }),
                BUTTON_NORMAL,
                BUTTON_HOVERED,
            ),
        };

        let color = match (available, interaction) {
            (false, _) => CARD_DISABLED,
            (true, Interaction::Hovered | Interaction::Pressed) => hovered,
            (true, Interaction::None) => normal,
        };
        if let Some(mut background) = world.entity_mut(entity).get_mut::<BackgroundColor>() {
            background.0 = color;
        }
        world.entity_mut(entity).insert(if available {
            CardGate::Open
        } else {
            CardGate::Shut
        });
        if matches!(interaction, Interaction::Hovered | Interaction::Pressed) {
            hint = Some(if available {
                price_words(world, &action)
            } else {
                card_hint(world, player, leading, &action, &refused)
            });
        }
    }
    // While a skill is armed, the line answers for what the cursor is over: why
    // the cast would refuse it.
    let aiming = match world.resource::<InputMode>() {
        InputMode::Targeting(TargetedOrder::Skill(_)) => *world.resource::<AimVerdict>(),
        InputMode::Normal
        | InputMode::PlacingBuild(_)
        | InputMode::PlacingWarp(_)
        | InputMode::Targeting(_) => AimVerdict::Idle,
    };
    let hint = match aiming {
        AimVerdict::Refuses(refusal) => aim_refusal_words(refusal).to_string(),
        AimVerdict::OutOfReach => "Out of reach".to_string(),
        AimVerdict::Takes | AimVerdict::Idle => hint.unwrap_or_default(),
    };
    let mut lines = world.query_filtered::<&mut Text, With<CardHint>>();
    for mut text in lines.iter_mut(world) {
        if text.0 != hint {
            text.0 = hint.clone();
        }
    }
}

/// Why an armed cast would refuse what the cursor is over, in words.
fn aim_refusal_words(refusal: AimRefusal) -> &'static str {
    match refusal {
        AimRefusal::Unaimed => "Pick a target the skill takes",
        AimRefusal::OffMap => "Off the map",
        AimRefusal::Unseen => "Not in sight",
        AimRefusal::WrongRelation => "Not a relation it can be cast on",
        AimRefusal::WrongKind => "Not something it can be cast on",
        AimRefusal::Uncarried => "It would do nothing to that",
        AimRefusal::Unheld => "The buff would not hold there",
        AimRefusal::LandingUnseen => "Cannot land where it cannot see",
    }
}

/// What the hovered live button costs: the price and the time of a train, a
/// build or a research; the costs and the cooldown of a cast; the costs of a
/// change of form. A cancel costs nothing and says nothing.
fn price_words(world: &World, action: &CardAction) -> String {
    let registry = world.resource::<ContentRegistry>();
    let priced = |price: &Price, ticks: Option<u32>| {
        let mut parts: Vec<String> = price_parts(price);
        if let Some(ticks) = ticks {
            parts.push(time::seconds_text(time::seconds(ticks)));
        }
        parts.join(", ")
    };
    match action {
        CardAction::Train(type_name) | CardAction::Warp(type_name) => {
            let def = registry
                .entity(type_name)
                .expect("a card button names a registered type");
            priced(&def.price, def.train_time)
        }
        CardAction::Build(type_name) => {
            let def = registry
                .entity(type_name)
                .expect("a card button names a registered type");
            priced(&def.price, def.rise_time())
        }
        CardAction::Research(research) => {
            let def = registry
                .research_def(*research)
                .expect("a card button names a registered research");
            priced(&def.price, Some(def.research_time))
        }
        CardAction::Skill(skill) | CardAction::PlayerSkill(skill) => {
            let def = registry
                .skill_def(*skill)
                .expect("a card button names a registered skill");
            let mut parts = match &def.caster {
                SkillCaster::Entity { costs, .. } => cost_parts(costs),
                SkillCaster::Player { price, .. } => price_parts(price),
            };
            parts.push(format!(
                "{} Cooldown",
                time::seconds_text(time::seconds(def.cooldown))
            ));
            parts.join(", ")
        }
        CardAction::Morph(type_name) => world
            .resource::<Leading>()
            .0
            .and_then(|id| world.resource::<EntityIndex>().interactable(world, id))
            .and_then(|entity| {
                entity_def::of(world, entity)
                    .morphs
                    .iter()
                    .find(|transition| transition.into_type() == type_name)
                    .map(|transition| {
                        let mut parts = cost_parts(transition.costs());
                        let ticks = entity_def::quantity_ticks(world, entity, transition.time());
                        parts.push(time::seconds_text(time::seconds(ticks)));
                        parts.join(", ")
                    })
            })
            .unwrap_or_default(),
        CardAction::CancelMorph | CardAction::CancelTrain | CardAction::CancelResearch => {
            String::new()
        }
        CardAction::Load => "Pick a unit to take in".to_string(),
        CardAction::Unload => "Let everyone inside out".to_string(),
    }
}

/// Each kind of a price in words: `60 Gold`.
fn price_parts(price: &Price) -> Vec<String> {
    price
        .iter()
        .map(|(kind, amount)| format!("{amount} {}", pretty_name(kind)))
        .collect()
}

/// Each cost in words: a price's kinds, `25 Energy`, `10 Health`.
fn cost_parts(costs: &[Cost]) -> Vec<String> {
    let mut parts = Vec::new();
    for cost in costs {
        match cost {
            Cost::Resources(price) => parts.extend(price_parts(price)),
            Cost::Energy(amount) => parts.push(format!("{amount} Energy")),
            Cost::Health(amount) => parts.push(format!("{amount} Health")),
        }
    }
    parts
}

/// Why a grayed card button is grayed, and what would light it: the unmet
/// part of a requirement in words, or what the start check refused.
fn card_hint(
    world: &mut World,
    player: PlayerId,
    leading: Option<Entity>,
    action: &CardAction,
    refused: &dyn Fn(&World, Order) -> Option<String>,
) -> String {
    // The one read that walks the queues, taken before the registry is held.
    let under_way = match action {
        CardAction::Research(research) => research_under_way(world, player, *research),
        CardAction::Train(_)
        | CardAction::Warp(_)
        | CardAction::Build(_)
        | CardAction::Skill(_)
        | CardAction::PlayerSkill(_)
        | CardAction::Morph(_)
        | CardAction::CancelMorph
        | CardAction::CancelTrain
        | CardAction::CancelResearch
        | CardAction::Load
        | CardAction::Unload => false,
    };
    let world: &World = world;
    let registry = world.resource::<ContentRegistry>();
    let needs = |requires: &[Requirement]| -> Option<String> {
        let unmet: Vec<String> = requires
            .iter()
            .filter_map(|entry| unmet_words(world, player, leading, entry))
            .collect();
        (!unmet.is_empty()).then(|| format!("Needs {}", unmet.join(" and ")))
    };
    let of_type = |type_name: &str| {
        registry
            .entity(type_name)
            .and_then(|def| needs(&def.requires))
    };
    // A bound tunnel end has its other end already, whatever raises it.
    let bound = |type_name: &str| {
        raising_refused(world, leading, type_name)
            .then(|| "Already bound to its other end".to_string())
    };
    match action {
        CardAction::Train(type_name) => of_type(type_name)
            .or_else(|| bound(type_name))
            .or_else(|| refused(world, Order::Train))
            .unwrap_or_default(),
        // The leading warper's refusal, or, when it may warp the type in, that
        // its own warp-in is on its way.
        CardAction::Warp(type_name) => leading
            .map(
                |warper| match warp::judge_warper(world, player, warper, type_name) {
                    Ok(()) => "Warp-in on its way".to_string(),
                    Err(refusal) => warp_refusal_words(world, warper, refusal),
                },
            )
            .unwrap_or_default(),
        CardAction::Build(type_name) => of_type(type_name)
            .or_else(|| bound(type_name))
            .or_else(|| {
                leading
                    .map(|entity| {
                        operation_words(world, entity, entity_def::operation(world, entity))
                    })
                    .filter(|words| !words.is_empty())
            })
            .unwrap_or_default(),
        CardAction::Research(research) => {
            if world
                .resource::<PlayerResearch>()
                .is_completed(player, *research)
            {
                "Already researched".to_string()
            } else if under_way {
                "Already under way".to_string()
            } else {
                registry
                    .research_def(*research)
                    .and_then(|def| needs(&def.requires))
                    .or_else(|| {
                        refused(
                            world,
                            Order::Research {
                                research: *research,
                            },
                        )
                    })
                    .unwrap_or_default()
            }
        }
        CardAction::Skill(skill) => {
            let unmet = registry
                .skill_def(*skill)
                .and_then(|def| needs(&def.requires));
            match leading {
                None => unmet.unwrap_or_else(|| "Nothing selected can cast it".to_string()),
                Some(entity) => {
                    match cast::judge_issue(world, player, entity, *skill, Aiming::Unpicked) {
                        Ok(()) => String::new(),
                        Err(CastRefusal::Unmet) => unmet.unwrap_or_default(),
                        Err(CastRefusal::Caster(Refusal::Incapable)) => {
                            "It cannot cast this".to_string()
                        }
                        Err(CastRefusal::Caster(refusal)) => refusal_words(world, entity, refusal),
                        Err(CastRefusal::Bound) => "Already bound to its other end".to_string(),
                        Err(CastRefusal::CoolingDown) => "Cooling down".to_string(),
                        Err(CastRefusal::Aim(refusal)) => aim_refusal_words(refusal).to_string(),
                        Err(CastRefusal::OutOfReach) => {
                            unreachable!("the card judges no picked aim, so no reach")
                        }
                    }
                }
            }
        }
        CardAction::PlayerSkill(skill) => registry
            .skill_def(*skill)
            .and_then(|def| needs(&def.requires))
            .unwrap_or_default(),
        // The change is read off the leading entity's own transition: its
        // requirements first, then what the start check refused.
        CardAction::Morph(type_name) => leading
            .and_then(|entity| {
                let transition = entity_def::of(world, entity)
                    .morphs
                    .iter()
                    .find(|transition| transition.into_type() == type_name)?;
                Some(needs(transition.requires()).or_else(|| {
                    refused(
                        world,
                        Order::Morph {
                            type_name: type_name.clone(),
                        },
                    )
                }))
            })
            .flatten()
            .unwrap_or_else(|| {
                format!(
                    "Nothing selected can become a {} now",
                    pretty_name(type_name)
                )
            }),
        CardAction::CancelMorph => "The change is committed".to_string(),
        CardAction::CancelTrain => "Nothing is being trained".to_string(),
        CardAction::CancelResearch => "Nothing is being researched".to_string(),
        CardAction::Load => leading
            .map(|entity| operation_words(world, entity, entity_def::operation(world, entity)))
            .unwrap_or_default(),
        CardAction::Unload => leading
            .and_then(|entity| {
                orders::can_start(world, entity, &Order::Unload { at: None })
                    .err()
                    .map(|refusal| (entity, refusal))
            })
            .map(|(entity, refusal)| match refusal {
                Refusal::NothingToDo => "Nobody inside".to_string(),
                Refusal::Incapable
                | Refusal::Rising
                | Refusal::Disabled
                | Refusal::Stranded
                | Refusal::TargetGone
                | Refusal::TargetUnfit
                | Refusal::Busy
                | Refusal::NoRoom
                | Refusal::OutOfReach
                | Refusal::NoSupply => refusal_words(world, entity, refusal),
            })
            .unwrap_or_default(),
    }
}

/// Why `warper` may not warp a unit in anywhere now, in words: the refusals
/// [`warp::judge_warper`] gives, which read no cell.
fn warp_refusal_words(world: &World, warper: Entity, refusal: WarpRefusal) -> String {
    match refusal {
        WarpRefusal::Incapable => "It cannot warp this in".to_string(),
        WarpRefusal::Warper(refusal) => refusal_words(world, warper, refusal),
        WarpRefusal::Busy => "Busy".to_string(),
        WarpRefusal::CoolingDown => "Cooling down".to_string(),
        WarpRefusal::Bound => "Already bound to its other end".to_string(),
        WarpRefusal::Unmet => "Its requirements are unmet".to_string(),
        WarpRefusal::NoSupply => "Not enough supply".to_string(),
        WarpRefusal::Unaffordable => "Not enough resources".to_string(),
        WarpRefusal::Blocked | WarpRefusal::Unseen | WarpRefusal::OutsideField => {
            unreachable!("the card judges the warper, never a cell")
        }
    }
}

/// Whether the leading entity, a bound tunnel end, may not raise one of
/// `type_name`, an end of its tunnel.
fn raising_refused(world: &World, leading: Option<Entity>, type_name: &str) -> bool {
    let Some(entity) = leading else {
        return false;
    };
    world
        .resource::<ContentRegistry>()
        .entity(type_name)
        .is_some_and(|def| tunnels::refuses_raising(world, entity, def))
}

/// Why `entity`, in `operation`, does not act, in words; empty when it
/// operates.
fn operation_words(world: &World, entity: Entity, operation: Operation) -> String {
    match operation {
        Operation::Operating => String::new(),
        Operation::Rising => still_rising_words(world, entity),
        Operation::Disabled(_) => "Switched off".to_string(),
        Operation::Stranded => "Waiting for room to come back".to_string(),
    }
}

/// The unmet part of one requirement in words, or `None` when it is met: an
/// `all` names each unmet branch, an `any` every branch when none is met. Each
/// leaf is judged once.
fn unmet_words(
    world: &World,
    player: PlayerId,
    leading: Option<Entity>,
    entry: &Requirement,
) -> Option<String> {
    match entry {
        Requirement::All(items) => {
            let unmet: Vec<String> = items
                .iter()
                .filter_map(|item| unmet_words(world, player, leading, item))
                .collect();
            (!unmet.is_empty()).then(|| unmet.join(" and "))
        }
        Requirement::Any(items) => {
            let mut unmet: Vec<String> = Vec::new();
            for item in items {
                match unmet_words(world, player, leading, item) {
                    Some(words) => unmet.push(words),
                    None => return None,
                }
            }
            Some(format!("({})", unmet.join(" or ")))
        }
        Requirement::Unless(item) => {
            requirements::met(world, player, leading, std::slice::from_ref(item))
                .then(|| format!("not {}", requirement_words(world, item)))
        }
        Requirement::EntityType(_)
        | Requirement::Tag(_)
        | Requirement::Research(_)
        | Requirement::Annexed(_)
        | Requirement::Health(_)
        | Requirement::Energy(_)
        | Requirement::Stat { .. }
        | Requirement::Risen
        | Requirement::Idle
        | Requirement::IdleFor(_)
        | Requirement::UnhurtFor(_)
        | Requirement::Over { .. } => {
            (!requirements::met(world, player, leading, std::slice::from_ref(entry)))
                .then(|| leaf_words(world, entry))
        }
    }
}

/// A whole requirement in words, met or not: an `all` joined by "and", an
/// `any` by "or", a negation as "not".
fn requirement_words(world: &World, entry: &Requirement) -> String {
    match entry {
        Requirement::All(items) => items
            .iter()
            .map(|item| requirement_words(world, item))
            .collect::<Vec<_>>()
            .join(" and "),
        Requirement::Any(items) => format!(
            "({})",
            items
                .iter()
                .map(|item| requirement_words(world, item))
                .collect::<Vec<_>>()
                .join(" or ")
        ),
        Requirement::Unless(item) => format!("not {}", requirement_words(world, item)),
        Requirement::EntityType(_)
        | Requirement::Tag(_)
        | Requirement::Research(_)
        | Requirement::Annexed(_)
        | Requirement::Health(_)
        | Requirement::Energy(_)
        | Requirement::Stat { .. }
        | Requirement::Risen
        | Requirement::Idle
        | Requirement::IdleFor(_)
        | Requirement::UnhurtFor(_)
        | Requirement::Over { .. } => leaf_words(world, entry),
    }
}

/// One leaf of a requirement in words: `a Spawning Pit`, `health under 34%`.
fn leaf_words(world: &World, entry: &Requirement) -> String {
    let registry = world.resource::<ContentRegistry>();
    match entry {
        Requirement::All(_) | Requirement::Any(_) | Requirement::Unless(_) => {
            unreachable!("a node is not a leaf")
        }
        Requirement::EntityType(name) => format!("a {}", pretty_name(name)),
        Requirement::Tag(tag) => format!("a {}", pretty_name(tag)),
        Requirement::Research(research) => pretty_name(
            registry
                .research_name(*research)
                .expect("a requirement names a registered research"),
        ),
        Requirement::Annexed(name) => format!("a {} docked", pretty_name(name)),
        Requirement::Health(bound) => format!("health {}", bound_words(*bound)),
        Requirement::Energy(bound) => format!("energy {}", bound_words(*bound)),
        Requirement::Stat { stat, bound } => format!(
            "{} {}",
            pretty_name(
                registry
                    .entity_stat_name(*stat)
                    .expect("a requirement names a registered stat")
            ),
            bound_words(*bound)
        ),
        Requirement::Risen => "finished building".to_string(),
        Requirement::Idle => "standing idle".to_string(),
        Requirement::IdleFor(ticks) => {
            format!("{} idle", time::seconds_words(time::seconds(*ticks)))
        }
        Requirement::UnhurtFor(ticks) => {
            format!("{} unhurt", time::seconds_words(time::seconds(*ticks)))
        }
        Requirement::Over {
            terrains,
            coverage,
            layers,
        } => {
            let ground = match terrains {
                Terrains::Any => "standing on the map".to_string(),
                Terrains::Only(_) => {
                    let names = registry
                        .terrains()
                        .filter(|&(_, terrain)| terrains.admits(terrain))
                        .map(|(name, _)| pretty_name(name))
                        .collect::<Vec<_>>()
                        .join(" or ");
                    match coverage {
                        Coverage::Every => format!("standing on {names}"),
                        Coverage::Any => format!("touching {names}"),
                    }
                }
            };
            // The layers are named only when some are left out.
            if *layers == registry.registered_layers() {
                ground
            } else {
                let names = registry
                    .layers()
                    .filter(|&(_, layer)| *layers & layer != LayerMask::EMPTY)
                    .map(|(name, _)| pretty_name(name))
                    .collect::<Vec<_>>()
                    .join(" or ");
                format!("{ground} ({names})")
            }
        }
    }
}

/// A bound in words: `under 20`, `at least 34%`.
fn bound_words(bound: Bound) -> String {
    let (side, number) = match bound.threshold() {
        Threshold::Under(number) => ("under", number),
        Threshold::AtLeast(number) => ("at least", number),
    };
    match bound {
        Bound::Amount(_) => format!("{side} {number}"),
        Bound::Share(_) => format!(
            "{side} {}%",
            (number.to_num::<f64>() * 100.0).round() as u32
        ),
    }
}

/// What the rising `entity` is doing, in words, by what brought it in.
fn rising_words(world: &World, entity: Entity) -> &'static str {
    match entity_def::rise_origin(world, entity) {
        Some(RiseOrigin::Founded { .. }) => "under construction",
        Some(RiseOrigin::Warped { .. }) => "warping in",
        Some(RiseOrigin::Summoned { .. }) => "summoning",
        None => unreachable!("only a rising entity is worded as rising"),
    }
}

/// Why the rising `entity` does not act yet, in words.
fn still_rising_words(world: &World, entity: Entity) -> String {
    format!("Still {}", rising_words(world, entity))
}

/// What the start check refused `entity`, in words.
fn refusal_words(world: &World, entity: Entity, refusal: Refusal) -> String {
    match refusal {
        Refusal::Incapable => "It cannot do this",
        Refusal::Rising => return still_rising_words(world, entity),
        Refusal::Disabled => "Switched off",
        Refusal::Stranded => "Waiting for room to come back",
        Refusal::NothingToDo => "Nothing to do",
        Refusal::TargetGone => "The target is gone",
        Refusal::TargetUnfit => "The target will not do",
        Refusal::Busy => "Busy",
        Refusal::NoRoom => "No room for it",
        Refusal::OutOfReach => "Out of reach",
        Refusal::NoSupply => "Not enough supply",
    }
    .to_string()
}

/// Whether any of the local player's entities is working on or queued for the
/// given research.
fn research_under_way(world: &mut World, player: PlayerId, research: ResearchId) -> bool {
    let mut query = world.query::<(&OwnerComponent, &OrderQueueComponent)>();
    query.iter(world).any(|(owner, queue)| {
        owner.player() == player
            && queue.0.iter().any(
                |entry| matches!(&entry.order, Order::Research { research: r } if *r == research),
            )
    })
}

/// Starts placing the button's building when a build button is clicked; the
/// existing placement flow then handles the ghost and the confirming click.
///
/// An annex is the exception: it stands in a dock of the building that raises
/// it and nowhere else, so the click sends the command at that dock's cell
/// instead of arming a placement.
pub fn build_card_input(world: &mut World) {
    let mut clicked: Vec<(Entity, Interaction, String, Option<CardGate>)> = Vec::new();
    let mut query = world.query_filtered::<
        (Entity, &Interaction, &BuildButton, Option<&CardGate>),
        Changed<Interaction>,
    >();
    for (entity, interaction, button, gate) in query.iter(world) {
        clicked.push((
            entity,
            *interaction,
            button.type_name.clone(),
            gate.copied(),
        ));
    }

    for (entity, interaction, type_name, gate) in clicked {
        match interaction {
            Interaction::Pressed if shut(gate.as_ref()) => {}
            Interaction::Pressed => {
                let annex = world
                    .resource::<ContentRegistry>()
                    .entity(&type_name)
                    .is_some_and(|def| def.annex.is_some());
                // The building that raises it is whatever the card is
                // showing, which is the selection's leading entity.
                let selected = world
                    .resource::<Leading>()
                    .0
                    .and_then(|id| world.resource::<EntityIndex>().interactable(world, id));
                match (annex, selected) {
                    (true, Some(selected)) => {
                        let builder = entity_def::simulation_id(world, selected);
                        // A builder may list an annex without offering a dock
                        // that takes it, and there is nowhere to send the
                        // order then.
                        let annex_def = world
                            .resource::<ContentRegistry>()
                            .entity(&type_name)
                            .expect("the card names a registered type")
                            .clone();
                        if let Some(at) = annex::dock_anchor_for(world, selected, &annex_def) {
                            world
                                .resource_mut::<PendingInput>()
                                .push(PlayerCommand::BuildEntity {
                                    builder,
                                    type_name,
                                    anchor: at,
                                    // As every other build click does: a
                                    // pending one is replaced rather than
                                    // piling a second order on the primary,
                                    // and a soft flush leaves its training be.
                                    flush: true,
                                });
                        }
                    }
                    // The card outlived the entity it was drawn for.
                    (true, None) => {}
                    (false, _) => {
                        *world.resource_mut::<InputMode>() = InputMode::PlacingBuild(type_name);
                    }
                }
            }
            Interaction::Hovered => set_background(world, entity, BUILD_HOVERED),
            Interaction::None => set_background(world, entity, BUILD_NORMAL),
        }
    }
}

/// Whether a gated button's last verdict grays it out. A button not judged
/// yet — the frame its card was built — passes the click on, and the
/// executor refuses what it must.
fn shut(gate: Option<&CardGate>) -> bool {
    match gate {
        Some(CardGate::Shut) => true,
        Some(CardGate::Open) => false,
        None => false,
    }
}

/// Paints one button's background.
fn set_background(world: &mut World, button: Entity, color: Color) {
    if let Some(mut background) = world.entity_mut(button).get_mut::<BackgroundColor>() {
        *background = BackgroundColor(color);
    }
}

/// Handles a click on a skill button: a self-cast fires for every selected
/// unit at once; a targeted skill arms the click that names the target.
pub fn skill_card_input(
    mut buttons: Query<
        (
            &Interaction,
            &SkillButton,
            &mut BackgroundColor,
            Option<&CardGate>,
        ),
        Changed<Interaction>,
    >,
    registry: Res<ContentRegistry>,
    session: Res<GameSession>,
    selection: Res<Selection>,
    mut mode: ResMut<InputMode>,
    mut pending: ResMut<PendingInput>,
) {
    for (interaction, button, mut color, gate) in &mut buttons {
        match interaction {
            Interaction::Pressed if shut(gate) => {}
            Interaction::Pressed => {
                let Some(def) = registry.skill_def(button.skill) else {
                    continue;
                };
                let target = def
                    .entity_effect()
                    .expect("entity types declare only entity-cast skills")
                    .target();
                match target {
                    // Self-cast: fires immediately for every selected unit that
                    // has the skill.
                    EntityCastTarget::Caster => {
                        let Some(local) = session.local_player() else {
                            continue;
                        };
                        for &caster in selection.get(local) {
                            pending.push(PlayerCommand::UseSkill {
                                skill: button.skill,
                                caster: SkillCasterRef::Entity(caster),
                                target: None,
                            });
                        }
                    }
                    // Targeted cast: arm the click that names the target.
                    EntityCastTarget::Standing { .. }
                    | EntityCastTarget::Ground { .. }
                    | EntityCastTarget::Fallen { .. } => {
                        *mode = InputMode::Targeting(TargetedOrder::Skill(button.skill));
                    }
                }
            }
            Interaction::Hovered => *color = BackgroundColor(SKILL_HOVERED),
            Interaction::None => *color = BackgroundColor(SKILL_NORMAL),
        }
    }
}

/// Casts its button's player skill when clicked.
pub fn player_skill_card_input(
    mut buttons: Query<
        (
            &Interaction,
            &PlayerSkillButton,
            &mut BackgroundColor,
            Option<&CardGate>,
        ),
        Changed<Interaction>,
    >,
    mut pending: ResMut<PendingInput>,
) {
    for (interaction, button, mut color, gate) in &mut buttons {
        match interaction {
            Interaction::Pressed if shut(gate) => {}
            Interaction::Pressed => {
                pending.push(PlayerCommand::UseSkill {
                    skill: button.skill,
                    caster: SkillCasterRef::Player,
                    target: None,
                });
            }
            Interaction::Hovered => *color = BackgroundColor(SKILL_HOVERED),
            Interaction::None => *color = BackgroundColor(SKILL_NORMAL),
        }
    }
}

/// Shows the player skill's cooldown on its button.
pub fn update_player_skill_cooldown(
    session: Res<GameSession>,
    registry: Res<ContentRegistry>,
    skills: Res<PlayerSkills>,
    buttons: Query<(&PlayerSkillButton, &Children)>,
    mut texts: Query<&mut Text>,
) {
    // A watcher casts nothing, so there is no cooldown of its own to label.
    let Some(local) = session.local_player() else {
        return;
    };
    for (button, children) in &buttons {
        let name = pretty_name(registry.skill_name(button.skill).unwrap_or("skill"));
        let label = cooldown_label(name, skills.cooldown(local, button.skill));
        for &child in children {
            if let Ok(mut text) = texts.get_mut(child)
                && text.0 != label
            {
                text.0 = label.clone();
            }
        }
    }
}

/// Shows the leading selected entity's skill cooldowns on its command-card
/// buttons, the same way the player skill button shows its own.
pub fn update_skill_cooldowns(
    registry: Res<ContentRegistry>,
    leading: Res<Leading>,
    entities: Query<(&EntityInfoComponent, &SkillsComponent)>,
    buttons: Query<(&SkillButton, &Children)>,
    mut texts: Query<&mut Text>,
) {
    let Some(id) = leading.0 else {
        return;
    };
    let Some(skills) = entities
        .iter()
        .find(|(info, _)| info.id() == id)
        .map(|(_, skills)| skills)
    else {
        return;
    };
    for (button, children) in &buttons {
        // A card still showing the last selection's buttons waits for its
        // rebuild: the new leader is not asked after a skill it lacks.
        if !skills.skills().any(|skill| skill == button.skill) {
            continue;
        }
        let name = pretty_name(registry.skill_name(button.skill).unwrap_or("skill"));
        let label = cooldown_label(name, skills.cooldown(button.skill));
        for &child in children {
            if let Ok(mut text) = texts.get_mut(child)
                && text.0 != label
            {
                text.0 = label.clone();
            }
        }
    }
}

/// A skill button's label: the bare name when ready, "name (Ns)" while the
/// cast recharges. Ticks are 20 Hz, so seconds are the remaining ticks over
/// twenty, rounded up.
fn cooldown_label(name: String, cooldown: Cooldown) -> String {
    match cooldown {
        Cooldown::Ready => name,
        Cooldown::Cooling { remaining } => format!("{name} ({}s)", remaining.div_ceil(20)),
    }
}

/// Rebuilds the control-group roster when the groups change: a chip per non-empty
/// group of the local player, labelled with its recall key and member count.
pub fn update_group_roster(
    session: Res<GameSession>,
    groups: Res<ControlGroups>,
    roster: Query<Entity, With<GroupRoster>>,
    chips: Query<Entity, With<GroupButton>>,
    mut commands: Commands,
) {
    if !groups.is_changed() {
        return;
    }
    let Ok(roster) = roster.single() else {
        return;
    };
    for chip in &chips {
        commands.entity(chip).despawn();
    }
    // A watcher holds no control groups; the chips stay despawned.
    let Some(local) = session.local_player() else {
        return;
    };
    commands.entity(roster).with_children(|parent| {
        for group in 0..control_groups::CONTROL_GROUP_COUNT {
            let count = groups.get(local, group).len();
            if count == 0 {
                continue;
            }
            // The recall key is a client concern: group index 0..9 maps to keys 1..9,0.
            let key = (group + 1) % control_groups::CONTROL_GROUP_COUNT;
            parent.spawn((
                GroupButton { group: group as u8 },
                card_button(&format!("{key}: {count}"), BUTTON_NORMAL),
            ));
        }
    });
}

/// Recalls a group when its roster chip is clicked.
pub fn group_roster_input(
    mut chips: Query<(&Interaction, &GroupButton, &mut BackgroundColor), Changed<Interaction>>,
    mut pending: ResMut<PendingInput>,
) {
    for (interaction, chip, mut color) in &mut chips {
        match interaction {
            Interaction::Pressed => pending.push(PlayerCommand::RecallGroup {
                group: chip.group,
                mode: SelectMode::Replace,
            }),
            Interaction::Hovered => *color = BackgroundColor(BUTTON_HOVERED),
            Interaction::None => *color = BackgroundColor(BUTTON_NORMAL),
        }
    }
}

/// Turns a content name like `town_hall` into a display name like `Town Hall`.
pub(crate) fn pretty_name(name: &str) -> String {
    name.split('_')
        .map(capitalized)
        .collect::<Vec<_>>()
        .join(" ")
}

/// `text` with its first letter capitalized, as a whole text starts.
pub(crate) fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

/// The topic an order-queue entry works, if it is a research entry.
fn working_topic(entry: &OrderEntry) -> Option<ResearchId> {
    if let Order::Research { research } = entry.order {
        Some(research)
    } else {
        None
    }
}
