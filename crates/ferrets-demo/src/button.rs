//! Clickable UI buttons.

use bevy::{
    ecs::{lifecycle::HookContext, world::DeferredWorld},
    picking::{
        events::{PointerClick, PointerPress},
        hover::Hovered,
        pointer::PointerButton,
    },
    prelude::*,
    ui::{InteractionDisabled, Pressed},
    ui_widgets::{Activate, ActivateOnPress, Button},
};

/// Held down, in every palette.
const PRESSED: Color = Color::srgb(0.35, 0.55, 0.35);
/// A label's color.
pub const LABEL: Color = Color::srgb(0.9, 0.9, 0.95);
/// A refused button's label color.
pub const LABEL_REFUSED: Color = Color::srgb(0.45, 0.45, 0.5);

/// The plain palette, gray-blue.
pub const PLAIN: Tint = Tint::new(
    Color::srgb(0.20, 0.20, 0.24),
    Color::srgb(0.30, 0.30, 0.38),
    Color::srgb(0.12, 0.12, 0.13),
);
/// The build palette, cool blue.
pub const BUILD: Tint = Tint::new(
    Color::srgb(0.16, 0.22, 0.30),
    Color::srgb(0.24, 0.32, 0.44),
    Color::srgb(0.10, 0.12, 0.16),
);
/// The skill palette, warm violet.
pub const SKILL: Tint = Tint::new(
    Color::srgb(0.26, 0.18, 0.30),
    Color::srgb(0.38, 0.26, 0.44),
    Color::srgb(0.14, 0.11, 0.16),
);
/// The research palette, teal.
pub const RESEARCH: Tint = Tint::new(
    Color::srgb(0.14, 0.28, 0.26),
    Color::srgb(0.20, 0.40, 0.38),
    Color::srgb(0.09, 0.14, 0.13),
);

/// When a button acts on a click.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
#[component(immutable, on_insert = mark_activation)]
pub enum Activation {
    /// Acts when the primary button goes down over it.
    Press,
    /// Acts when the primary button comes up over it.
    Release,
}

/// The colors a button is painted in, one per state it shows.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Tint {
    /// At rest.
    pub normal: Color,
    /// Under the pointer.
    pub hovered: Color,
    /// Held down.
    pub pressed: Color,
    /// Refusing clicks.
    pub refused: Color,
}

impl Tint {
    /// A palette resting in `normal`, lit to `hovered`, refused in `refused`
    /// and held in the color every palette shares.
    const fn new(normal: Color, hovered: Color, refused: Color) -> Self {
        Self {
            normal,
            hovered,
            pressed: PRESSED,
            refused,
        }
    }

    /// This palette's color for `state`.
    fn of(&self, state: ButtonState) -> Color {
        match state {
            ButtonState::Refused => self.refused,
            ButtonState::Held => self.pressed,
            ButtonState::Pointed => self.hovered,
            ButtonState::Resting => self.normal,
        }
    }
}

/// A click on a button by the primary pointer button, in the button's
/// [`Activation`].
#[derive(EntityEvent, Clone, Copy, Debug)]
pub struct Pushed {
    /// The button pushed.
    pub entity: Entity,
}

/// A button's label, painted by its button.
#[derive(Component)]
pub struct ButtonLabel;

/// Buttons on every screen: their clicks, holds and paint.
pub fn plugin(app: &mut App) {
    app.init_resource::<LastPointer>()
        .add_observer(note_press)
        .add_observer(note_click)
        .add_observer(drop_foreign_hold)
        .add_observer(end_refused_hold)
        .add_observer(relay)
        // After every pass that refuses or allows a button this frame.
        .add_systems(PostUpdate, paint);
}

/// A clickable node acting in `activation`, painted by `tint`, resting in
/// `normal` until the first paint. Its content is [`label`] children: any
/// other child is a pick target of its own unless it ignores picks.
pub fn widget(activation: Activation, tint: Tint) -> impl Bundle {
    (
        Button,
        Hovered::default(),
        activation,
        tint,
        BackgroundColor(tint.normal),
    )
}

/// A button's label in `size` pixels, which the pointer passes through to
/// its button.
pub fn label(text: impl Into<String>, size: f32) -> impl Bundle {
    (
        Text::new(text),
        TextFont {
            font_size: FontSize::Px(size),
            ..default()
        },
        TextColor(LABEL),
        ButtonLabel,
        Pickable::IGNORE,
    )
}

/// Refuses `entity`'s clicks, or takes them again, when that changes.
pub fn set_refused(entity: &mut EntityWorldMut, refused: bool) {
    match (refused, entity.contains::<InteractionDisabled>()) {
        (true, false) => {
            entity.insert(InteractionDisabled);
        }
        (false, true) => {
            entity.remove::<InteractionDisabled>();
        }
        (true, true) | (false, false) => {}
    }
}

/// What a button shows, in order of precedence.
#[derive(Clone, Copy)]
enum ButtonState {
    /// It refuses clicks ([`InteractionDisabled`]).
    Refused,
    /// It is held down ([`Pressed`]).
    Held,
    /// The pointer is over it.
    Pointed,
    /// None of the others.
    Resting,
}

impl ButtonState {
    /// The state of a button hovered, held and refused as given.
    fn of(hovered: &Hovered, held: bool, refused: bool) -> Self {
        if refused {
            Self::Refused
        } else if held {
            Self::Held
        } else if hovered.get() {
            Self::Pointed
        } else {
            Self::Resting
        }
    }
}

/// The last pointer press or click on a button, until an activation uses it.
#[derive(Resource, Default)]
struct LastPointer(Option<PointerEdge>);

/// A pointer press or click on a button.
#[derive(Clone, Copy)]
struct PointerEdge {
    /// The button pressed or clicked.
    entity: Entity,
    /// The edge: going down, or coming up over the button it went down on.
    edge: Activation,
    /// The pointer button that made it.
    pressed_by: PointerButton,
}

/// Notes a pointer press on a button.
fn note_press(
    press: On<PointerPress>,
    buttons: Query<(), With<Button>>,
    mut last: ResMut<LastPointer>,
) {
    if buttons.contains(press.entity) {
        last.0 = Some(PointerEdge {
            entity: press.entity,
            edge: Activation::Press,
            pressed_by: press.button,
        });
    }
}

/// Notes a pointer click on a button.
fn note_click(
    click: On<PointerClick>,
    buttons: Query<(), With<Button>>,
    mut last: ResMut<LastPointer>,
) {
    if buttons.contains(click.entity) {
        last.0 = Some(PointerEdge {
            entity: click.entity,
            edge: Activation::Release,
            pressed_by: click.button,
        });
    }
}

/// Lets go of a button held by a pointer button other than the primary one.
fn drop_foreign_hold(held: On<Insert<Pressed>>, last: Res<LastPointer>, mut commands: Commands) {
    if let Some(made) = last.0
        && made.entity == held.entity
        && made.pressed_by != PointerButton::Primary
    {
        commands.entity(held.entity).remove::<Pressed>();
    }
}

/// Lets go of a button the moment it refuses clicks.
fn end_refused_hold(refused: On<Insert<InteractionDisabled>>, mut commands: Commands) {
    commands.entity(refused.entity).try_remove::<Pressed>();
}

/// Passes a widget's activation on as [`Pushed`] when the primary pointer
/// button made it on the button's own edge.
fn relay(
    activate: On<Activate>,
    mut last: ResMut<LastPointer>,
    buttons: Query<&Activation>,
    mut commands: Commands,
) {
    let Some(made) = last.0.take() else {
        return;
    };
    let Ok(&activation) = buttons.get(activate.entity) else {
        return;
    };
    if made.entity == activate.entity
        && made.pressed_by == PointerButton::Primary
        && made.edge == activation
    {
        commands.trigger(Pushed {
            entity: activate.entity,
        });
    }
}

/// Paints every button, and its [`ButtonLabel`]s, in its state's colors.
fn paint(
    mut buttons: Query<(
        &Tint,
        &Hovered,
        Has<Pressed>,
        Has<InteractionDisabled>,
        &mut BackgroundColor,
        Option<&Children>,
    )>,
    mut labels: Query<&mut TextColor, With<ButtonLabel>>,
) {
    for (tint, hovered, held, refused, mut background, children) in &mut buttons {
        let state = ButtonState::of(hovered, held, refused);
        background.set_if_neq(BackgroundColor(tint.of(state)));
        let label = match state {
            ButtonState::Refused => LABEL_REFUSED,
            ButtonState::Held | ButtonState::Pointed | ButtonState::Resting => LABEL,
        };
        for &child in children.into_iter().flatten() {
            if let Ok(mut color) = labels.get_mut(child) {
                color.set_if_neq(TextColor(label));
            }
        }
    }
}

/// Gives a press button the widget's press marker, and takes it from a
/// release button.
fn mark_activation(mut world: DeferredWorld, context: HookContext) {
    let activation = *world
        .get::<Activation>(context.entity)
        .expect("the hook runs on the component it is declared on");
    let mut commands = world.commands();
    let mut entity = commands.entity(context.entity);
    match activation {
        Activation::Press => {
            entity.insert(ActivateOnPress);
        }
        Activation::Release => {
            entity.remove::<ActivateOnPress>();
        }
    }
}
