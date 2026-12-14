//! How the demo's buttons turn a pointer's press and release into an action.

mod utils;

use std::assert_matches;

use bevy::{
    picking::{
        InteractionPlugin, PickingPlugin,
        backend::{HitData, PointerHits},
        hover::Hovered,
        pointer::{PointerAction, PointerButton, PointerId, PointerInput},
    },
    prelude::*,
    state::app::StatesPlugin,
    ui::{InteractionDisabled, Pressed},
    ui_widgets::Activate,
};

use ferrets_demo::{
    self,
    button::{self, Activation, Pushed},
    hud::{CardButton, LeaveButton},
    lobby::{LobbyButton, LobbyConfig},
    menu::MenuButton,
    settings::Settings,
    states::{GameState, LobbyMode},
};

//
// ─── Activation ───────────────────────────────────────────────────────────────
//

#[test]
fn press_button_acts_on_press_and_release_button_on_release() {
    for (activation, after_press) in [(Activation::Press, 1), (Activation::Release, 0)] {
        let mut app = buttons_app();
        let entity = spawn_button(&mut app, activation);

        utils::press(&mut app, entity, PointerButton::Primary);
        assert_eq!(
            utils::pushes(&app),
            after_press,
            "{activation:?} after its press"
        );
        utils::release(&mut app, entity, PointerButton::Primary);
        assert_eq!(utils::pushes(&app), 1, "{activation:?} after its release");
    }
}

#[test]
fn activation_changed_on_live_button_moves_its_edge() {
    let mut app = buttons_app();
    let entity = spawn_button(&mut app, Activation::Press);
    app.world_mut()
        .entity_mut(entity)
        .insert(Activation::Release);
    app.world_mut().flush();

    utils::press(&mut app, entity, PointerButton::Primary);
    assert_eq!(utils::pushes(&app), 0);
    utils::release(&mut app, entity, PointerButton::Primary);
    assert_eq!(utils::pushes(&app), 1);
}

#[test]
fn activation_on_button_other_than_one_pointer_pressed_pushes_nothing() {
    let mut app = buttons_app();
    let pressed = spawn_button(&mut app, Activation::Release);
    let other = spawn_button(&mut app, Activation::Press);
    // A press on a release button activates nothing yet.
    utils::press(&mut app, pressed, PointerButton::Primary);

    // An activation no pointer made on another button, as a key on a
    // focused one would.
    app.world_mut().trigger(Activate { entity: other });
    app.world_mut().flush();

    assert_eq!(utils::pushes(&app), 0);
}

#[test]
fn activation_without_its_own_pointer_edge_pushes_nothing() {
    let mut app = buttons_app();
    let entity = spawn_button(&mut app, Activation::Release);
    utils::press(&mut app, entity, PointerButton::Primary);
    utils::release(&mut app, entity, PointerButton::Primary);
    assert_eq!(utils::pushes(&app), 1);

    // An activation no pointer made, as a key on a focused button would.
    app.world_mut().trigger(Activate { entity });
    app.world_mut().flush();

    assert_eq!(utils::pushes(&app), 1);
}

//
// ─── Pointer button ───────────────────────────────────────────────────────────
//

#[test]
fn secondary_and_middle_buttons_push_nothing_and_hold_nothing() {
    for activation in [Activation::Press, Activation::Release] {
        for other in [PointerButton::Secondary, PointerButton::Middle] {
            let mut app = buttons_app();
            let entity = spawn_button(&mut app, activation);

            utils::press(&mut app, entity, other);
            assert!(!held(&app, entity), "{activation:?} {other:?} pressed");
            utils::release(&mut app, entity, other);
            assert_eq!(utils::pushes(&app), 0, "{activation:?} {other:?}");
        }
    }
}

#[test]
fn primary_press_after_secondary_one_still_pushes() {
    let mut app = buttons_app();
    let entity = spawn_button(&mut app, Activation::Press);

    utils::press(&mut app, entity, PointerButton::Secondary);
    utils::press(&mut app, entity, PointerButton::Primary);

    assert_eq!(utils::pushes(&app), 1);
}

//
// ─── Hold ─────────────────────────────────────────────────────────────────────
//

#[test]
fn button_refused_while_held_lets_go() {
    let mut app = buttons_app();
    let entity = spawn_button(&mut app, Activation::Press);
    utils::press(&mut app, entity, PointerButton::Primary);
    assert!(held(&app, entity));

    app.world_mut()
        .entity_mut(entity)
        .insert(InteractionDisabled);
    app.world_mut().flush();
    assert!(!held(&app, entity));

    // Allowed again, its next press acts.
    utils::release(&mut app, entity, PointerButton::Primary);
    app.world_mut()
        .entity_mut(entity)
        .remove::<InteractionDisabled>();
    utils::press(&mut app, entity, PointerButton::Primary);
    // The press before the refusal and the one after it.
    assert_eq!(utils::pushes(&app), 2);
}

//
// ─── Paint ────────────────────────────────────────────────────────────────────
//

#[test]
fn button_is_painted_in_its_state_color() {
    let mut app = buttons_app();
    let rest = spawn_painted(&mut app, Shown::Resting);
    let hovered = spawn_painted(&mut app, Shown::Hovered);
    let held = spawn_painted(&mut app, Shown::Held);
    let refused = spawn_painted(&mut app, Shown::Refused);

    app.update();

    for (entity, color, label) in [
        (rest, button::BUILD.normal, button::LABEL),
        (hovered, button::BUILD.hovered, button::LABEL),
        (held, button::BUILD.pressed, button::LABEL),
        (refused, button::BUILD.refused, button::LABEL_REFUSED),
    ] {
        assert_eq!(background(&app, entity), color);
        assert_eq!(label_color(&app, entity), label);
    }
}

#[test]
fn button_paints_only_its_label_text() {
    let mut app = buttons_app();
    let price = Color::srgb(1.0, 0.35, 0.3);
    let entity = app
        .world_mut()
        .spawn((
            button::widget(Activation::Release, button::BUILD),
            InteractionDisabled,
            children![
                button::label("Barracks", 15.0),
                (Text::new("150"), TextColor(price))
            ],
        ))
        .id();

    app.update();

    let children: Vec<Entity> = app
        .world()
        .get::<Children>(entity)
        .expect("a labeled button")
        .to_vec();
    let color = |child: Entity| app.world().get::<TextColor>(child).map(|color| color.0);
    assert_eq!(color(children[0]), Some(button::LABEL_REFUSED));
    assert_eq!(
        color(children[1]),
        Some(price),
        "a text of its own keeps its color"
    );
}

#[test]
fn button_label_lets_pointer_through_to_its_button() {
    let mut app = buttons_app();
    app.add_plugins((PickingPlugin, InteractionPlugin));
    app.world_mut().spawn(PointerId::Mouse);
    let entity = app
        .world_mut()
        .spawn((
            button::widget(Activation::Release, button::PLAIN),
            children![button::label("Back", 18.0)],
        ))
        .id();
    let label = app
        .world()
        .get::<Children>(entity)
        .expect("a labeled button")[0];

    // Pressed over the label, which lies on its button.
    pick(
        &mut app,
        &[label, entity],
        PointerAction::Press(PointerButton::Primary),
    );
    // Let go over the button's padding beside it.
    pick(
        &mut app,
        &[entity],
        PointerAction::Release(PointerButton::Primary),
    );

    assert_eq!(utils::pushes(&app), 1);
}

#[test]
fn button_rests_in_normal_color_before_first_paint() {
    let mut app = App::new();
    let entity = app
        .world_mut()
        .spawn(button::widget(Activation::Release, button::RESEARCH))
        .id();

    assert_eq!(background(&app, entity), button::RESEARCH.normal);
}

//
// ─── Screens ──────────────────────────────────────────────────────────────────
//

#[test]
fn each_screen_answers_only_its_own_buttons() {
    // The screen's own button first: a handler of another screen acting
    // after it would overwrite the transition it asked for, and the command
    // card's, with no game to command, would panic.
    for (state, wanted) in [
        (GameState::Menu, GameState::Lobby),
        (GameState::Lobby, GameState::Menu),
        (GameState::InGame, GameState::Menu),
    ] {
        let mut app = App::new();
        app.add_plugins((StatesPlugin, ferrets_demo::screen_buttons));
        app.insert_state(state);
        app.insert_resource(LobbyMode::Local);
        app.init_resource::<Settings>();
        app.insert_resource(LobbyConfig::for_mode(
            LobbyMode::Local,
            &Settings::default(),
        ));
        let menu = app
            .world_mut()
            .spawn(MenuButton::Lobby(LobbyMode::Local))
            .id();
        let back = app.world_mut().spawn(LobbyButton::Back).id();
        let leave = app.world_mut().spawn(LeaveButton).id();
        let card = app.world_mut().spawn(CardButton::CancelTrain).id();
        let own = match state {
            GameState::Menu => menu,
            GameState::Lobby => back,
            GameState::InGame => leave,
        };

        let others = [menu, back, leave, card]
            .into_iter()
            .filter(|&entity| entity != own);
        for entity in std::iter::once(own).chain(others) {
            app.world_mut().trigger(Pushed { entity });
            app.world_mut().flush();
        }

        assert_matches!(
            app.world().resource::<NextState<GameState>>(),
            NextState::Pending(next) if *next == wanted,
            "{state:?}"
        );
    }
}

//
// ─── Helpers ──────────────────────────────────────────────────────────────────
//

/// An app running the widget's pointer observers and the demo's buttons,
/// counting every push.
fn buttons_app() -> App {
    let mut app = App::new();
    utils::count_pushes(&mut app);
    app
}

/// A plain button acting in `activation`.
fn spawn_button(app: &mut App, activation: Activation) -> Entity {
    let entity = app
        .world_mut()
        .spawn(button::widget(activation, button::PLAIN))
        .id();
    app.world_mut().flush();
    entity
}

/// Runs a frame with the pointer over `under`, nearest first, doing
/// `action` there.
fn pick(app: &mut App, under: &[Entity], action: PointerAction) {
    let picks = under
        .iter()
        .enumerate()
        .map(|(depth, &entity)| {
            (
                entity,
                HitData::new(Entity::PLACEHOLDER, depth as f32, None, None),
            )
        })
        .collect();
    app.world_mut()
        .write_message(PointerHits::new(PointerId::Mouse, picks, 0.0));
    for action in [PointerAction::Move { delta: Vec2::ZERO }, action] {
        app.world_mut().write_message(PointerInput::new(
            PointerId::Mouse,
            utils::location(),
            action,
        ));
    }
    app.update();
}

/// Whether `entity` is held down.
fn held(app: &App, entity: Entity) -> bool {
    app.world().entity(entity).contains::<Pressed>()
}

/// The state a painted test button is put in.
#[derive(Clone, Copy)]
enum Shown {
    /// Neither hovered, held nor refused.
    Resting,
    /// Under the pointer.
    Hovered,
    /// Under the pointer and held down.
    Held,
    /// Under the pointer and refusing clicks.
    Refused,
}

/// A labeled build-tinted button in the state `shown`.
fn spawn_painted(app: &mut App, shown: Shown) -> Entity {
    let mut entity = app.world_mut().spawn((
        button::widget(Activation::Release, button::BUILD),
        children![button::label("Barracks", 15.0)],
    ));
    match shown {
        Shown::Resting => {}
        Shown::Hovered => {
            entity.insert(Hovered(true));
        }
        Shown::Held => {
            entity.insert((Hovered(true), Pressed));
        }
        Shown::Refused => {
            entity.insert((Hovered(true), InteractionDisabled));
        }
    }
    entity.id()
}

/// The background color `entity` is painted in.
fn background(app: &App, entity: Entity) -> Color {
    app.world()
        .get::<BackgroundColor>(entity)
        .expect("a button carries a background")
        .0
}

/// The color `entity`'s label is painted in.
fn label_color(app: &App, entity: Entity) -> Color {
    let label = app
        .world()
        .get::<Children>(entity)
        .expect("a labeled button")[0];
    app.world()
        .get::<TextColor>(label)
        .expect("a label carries a color")
        .0
}
