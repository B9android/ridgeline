//! The keys, on a card toggled with F1 (or the tab in the corner).

use super::{Action, HudFonts, card::Hoverable, show, theme::*};
use crate::{AppState, GameSet};
use bevy::prelude::*;

pub fn plugin(app: &mut App) {
    app.add_systems(OnEnter(AppState::Battle), setup).add_systems(Update, toggle.in_set(GameSet::Present));
}

#[derive(Component)]
struct Card;

const KEYS: &[(&str, &str)] = &[
    ("Left click", "select a unit (Shift adds, Tab all)"),
    ("Right click", "march the selection there"),
    ("1  2  3", "line, column, square"),
    ("H", "halt"),
    ("J / L", "the general attacks / holds and digs in, at the cursor"),
    ("K / G", "horse charge / guns move up, at the cursor"),
    ("M", "march by road and deploy at the cursor"),
    ("B", "lay out field works (B again for the next)"),
    ("Shift", "orders arrive at once (the general's eye)"),
    ("Space  + -", "pause, faster, slower"),
    ("WASD  Q E  R F", "pan, turn, tilt; the wheel zooms"),
    ("T", "tilt-shift focus on or off"),
    ("Y", "school of war: the doctrine trees"),
    ("P", "campaign: works at the town nearest the cursor"),
    ("U  I  O", "campaign: raise foot, horse, guns"),
    ("C  N", "campaign: the map; the army (raise, rename)"),
    ("F5", "campaign: quick save"),
    ("Esc", "book of orders: save, load, leave"),
    ("F1", "this card"),
];

fn setup(mut commands: Commands, fonts: Res<HudFonts>) {
    let f = &*fonts;
    // The tab that opens it, to the left of the survey map.
    commands.spawn((
        paper(Node { position_type: PositionType::Absolute, bottom: px(8), right: px(268), padding: UiRect::axes(px(10), px(4)), ..default() }),
        Action::Key(KeyCode::F1),
        Hoverable,
        Name::new("hud: keys tab"),
        children![label(&f.body, "F1  Keys", 14.0, INK)],
    ));
    commands
        .spawn((
            paper(Node {
                position_type: PositionType::Absolute,
                // ui: above the unit card, so the two never overlap.
                top: px(120),
                right: px(268),
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(px(12)),
                display: Display::None,
                ..default()
            }),
            Card,
            GlobalZIndex(40),
            Name::new("hud: keys"),
        ))
        .with_children(|c| {
            c.spawn(label(&f.title, "Orders and Keys", 20.0, INK));
            c.spawn(rule());
            c.spawn(Node {
                display: Display::Grid,
                grid_template_columns: vec![GridTrack::px(130.0), GridTrack::px(330.0)],
                row_gap: px(2),
                ..default()
            })
            .with_children(|g| {
                for (k, what) in KEYS {
                    g.spawn(label(&f.title, *k, 14.0, INK));
                    g.spawn(label(&f.body, *what, 14.0, INK));
                }
            });
        });
}

fn toggle(keys: Res<ButtonInput<KeyCode>>, mut card: Query<&mut Node, With<Card>>, mut open: ResMut<super::screens::HelpOpen>) {
    if keys.just_pressed(KeyCode::F1) {
        open.0 = !open.0;
    }
    if keys.just_pressed(KeyCode::Escape) {
        open.0 = false;
    }
    for mut n in &mut card {
        show(&mut n, open.0);
    }
}
