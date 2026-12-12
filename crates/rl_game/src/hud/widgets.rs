//! Small pieces the sheets and menus share: paper buttons with a gilt edge
//! on hover, choice rows where one option is pressed in, and headings.
//! They work in every app state (the main menu has no HUD around it).
//! Buttons lift a touch under the pointer (`ui_motion`).

use super::theme::*;
use bevy::{picking::hover::Hovered, prelude::*};

pub fn plugin(app: &mut App) {
    app.add_systems(Update, hover);
}

/// A clickable paper control. `on` draws it pressed in (a chosen option).
#[derive(Component, Clone, Copy, Default)]
#[require(Hovered, crate::ui_motion::Lift)]
pub struct PaperButton {
    pub on: bool,
    pub disabled: bool,
}

/// A paper button with a caption. `tag` says what it does (the caller's
/// observer reads it on click).
pub fn button(
    p: &mut ChildSpawnerCommands,
    f: &Handle<Font>,
    text: &str,
    size: f32,
    tag: impl Bundle,
) -> Entity {
    button_with(
        p,
        f,
        text,
        size,
        PaperButton::default(),
        Node::default(),
        tag,
    )
}

/// [`button`] with a state and extra layout.
pub fn button_with(
    p: &mut ChildSpawnerCommands,
    f: &Handle<Font>,
    text: &str,
    size: f32,
    state: PaperButton,
    node: Node,
    tag: impl Bundle,
) -> Entity {
    let ink = if state.disabled { INK_FAINT } else { INK };
    p.spawn((
        Node {
            padding: UiRect::axes(px(size * 0.7), px(size * 0.22)),
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(3)),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..node
        },
        BackgroundColor(if state.on { PAPER_DEEP } else { PAPER_HI }),
        BorderColor::all(if state.on { RULE } else { RULE.with_alpha(0.7) }),
        Outline {
            width: px(1.5),
            offset: px(1),
            color: Color::NONE,
        },
        state,
        tag,
        children![(label(f, text, size, ink), Pickable::IGNORE)],
    ))
    .id()
}

/// A row of choices, the chosen one pressed in. `tag(i)` marks option i.
pub fn choices<T: Bundle>(
    p: &mut ChildSpawnerCommands,
    f: &Handle<Font>,
    options: &[&str],
    chosen: usize,
    size: f32,
    tag: impl Fn(usize) -> T,
) {
    p.spawn(Node {
        flex_direction: FlexDirection::Row,
        flex_wrap: FlexWrap::Wrap,
        column_gap: px(4),
        row_gap: px(4),
        ..default()
    })
    .with_children(|r| {
        for (i, o) in options.iter().enumerate() {
            button_with(
                r,
                f,
                o,
                size,
                PaperButton {
                    on: i == chosen,
                    disabled: false,
                },
                Node::default(),
                tag(i),
            );
        }
    });
}

/// A small-capitals heading over a rule.
pub fn heading(p: &mut ChildSpawnerCommands, f: &Handle<Font>, text: &str, size: f32) {
    p.spawn(Node {
        flex_direction: FlexDirection::Column,
        margin: UiRect::top(px(8)),
        ..default()
    })
    .with_children(|h| {
        h.spawn(label(f, text, size, INK));
        h.spawn(rule());
    });
}

fn hover(
    mut q: Query<
        (&Hovered, &PaperButton, &mut Outline),
        Or<(Changed<Hovered>, Changed<PaperButton>)>,
    >,
) {
    for (h, b, mut o) in &mut q {
        let c = if h.get() && !b.disabled {
            GILT
        } else {
            Color::NONE
        };
        if o.color != c {
            o.color = c;
        }
    }
}
