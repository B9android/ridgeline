//! The HUD's look: laid paper, iron-gall ink and gilt rules, set in an
//! 18th-century face, so the panels read as a staff officer's papers laid on
//! the model table rather than a computer screen.
//!
//! Fonts (SIL Open Font License, see `assets/fonts/OFL-*.txt`):
//! IM Fell English SC for titles, EB Garamond for everything else.

use bevy::prelude::*;
use bevy::text::{FontSize, FontSource, FontWeight};
use rl_sim::{Arm, Morale, Side};

pub const PAPER: Color = Color::srgba(0.925, 0.885, 0.790, 0.94);
pub const PAPER_DEEP: Color = Color::srgba(0.845, 0.785, 0.665, 0.96);
pub const PAPER_HI: Color = Color::srgb(0.975, 0.950, 0.875);
pub const INK: Color = Color::srgb(0.16, 0.12, 0.08);
pub const INK_SOFT: Color = Color::srgb(0.42, 0.34, 0.25);
pub const INK_FAINT: Color = Color::srgba(0.42, 0.34, 0.25, 0.55);
pub const RULE: Color = Color::srgb(0.50, 0.38, 0.22);
pub const GILT: Color = Color::srgb(0.76, 0.58, 0.24);
pub const FRENCH: Color = Color::srgb(0.17, 0.28, 0.60);
pub const ALLIED: Color = Color::srgb(0.70, 0.15, 0.13);
pub const GOOD: Color = Color::srgb(0.24, 0.44, 0.19);
pub const WARN: Color = Color::srgb(0.78, 0.50, 0.10);
pub const BAD: Color = Color::srgb(0.68, 0.13, 0.10);
pub const BACKDROP: Color = Color::srgba(0.04, 0.03, 0.02, 0.55);

/// Body and title faces.
#[derive(Resource, Clone)]
pub struct HudFonts {
    pub title: Handle<Font>,
    pub body: Handle<Font>,
}

pub fn load_fonts(mut commands: Commands, mut fonts: ResMut<Assets<Font>>) {
    let title = fonts.add(Font::from_bytes(include_bytes!("../../assets/fonts/IMFellEnglishSC.ttf").to_vec()));
    let body = fonts.add(Font::from_bytes(include_bytes!("../../assets/fonts/EBGaramond.ttf").to_vec()));
    commands.insert_resource(HudFonts { title, body });
}

pub fn font(f: &Handle<Font>, size: f32) -> TextFont {
    TextFont { font: FontSource::Handle(f.clone()), font_size: FontSize::Px(size), ..default() }
}

pub fn bold(f: &Handle<Font>, size: f32) -> TextFont {
    TextFont { weight: FontWeight::SEMIBOLD, ..font(f, size) }
}

/// A run of text.
pub fn label(f: &Handle<Font>, s: impl Into<String>, size: f32, color: Color) -> (Text, TextFont, TextColor) {
    (Text::new(s), font(f, size), TextColor(color))
}

/// A sheet of paper: ruled border, rounded corners and a soft shadow.
pub fn paper(node: Node) -> (Node, BackgroundColor, BorderColor, BoxShadow) {
    (
        Node { border: UiRect::all(px(1.5)), border_radius: BorderRadius::all(px(3)), ..node },
        BackgroundColor(PAPER),
        BorderColor::all(RULE),
        BoxShadow::new(Color::srgba(0.0, 0.0, 0.0, 0.38), px(0), px(3), px(0), px(10)),
    )
}

/// A thin horizontal rule.
pub fn rule() -> (Node, BackgroundColor) {
    (Node { height: px(1), width: percent(100), margin: UiRect::vertical(px(4)), ..default() }, BackgroundColor(RULE.with_alpha(0.45)))
}

/// A gauge: a sunk trough with a fill whose width the caller sets.
/// Returns the trough; the fill is its only child, tagged with `tag`.
pub fn gauge(parent: &mut ChildSpawnerCommands, width: Val, height: f32, color: Color, tag: impl Bundle) {
    parent
        .spawn((
            Node { width, height: px(height), border: UiRect::all(px(1)), border_radius: BorderRadius::all(px(2)), ..default() },
            BackgroundColor(PAPER_DEEP),
            BorderColor::all(RULE.with_alpha(0.7)),
        ))
        .with_children(|t| {
            t.spawn((Node { width: percent(0), height: percent(100), ..default() }, BackgroundColor(color), tag));
        });
}

pub fn side_color(side: Side) -> Color {
    match side {
        Side::French => FRENCH,
        Side::Allied => ALLIED,
    }
}

pub fn side_name(side: Side) -> &'static str {
    match side {
        Side::French => "French",
        Side::Allied => "Allied",
    }
}

pub fn morale_color(m: Morale) -> Color {
    match m {
        Morale::Steady => GOOD,
        Morale::Shaken => Color::srgb(0.55, 0.52, 0.16),
        Morale::Wavering => WARN,
        Morale::Routing => BAD,
    }
}

/// 0..1 -> good / warn / bad.
pub fn level_color(v: f32) -> Color {
    if v > 0.6 {
        GOOD
    } else if v > 0.3 {
        WARN
    } else {
        BAD
    }
}

pub fn arm_name(a: Arm) -> &'static str {
    match a {
        Arm::Infantry => "Foot",
        Arm::Cavalry => "Horse",
        Arm::Artillery => "Guns",
    }
}

/// Clock time of day as "09:15".
pub fn hm(t: i64) -> String {
    format!("{:02}:{:02}", t / 3600 % 24, t / 60 % 60)
}

/// "4,116".
pub fn thousands(n: u32) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// A unit's arm as a map symbol: a framed box with a cross (foot), a single
/// slash (horse) or a ball (guns), in the side's colour.
pub fn arm_symbol(parent: &mut ChildSpawnerCommands, size: f32, tag: impl Bundle) {
    parent
        .spawn((
            Node {
                width: px(size),
                height: px(size * 0.72),
                border: UiRect::all(px(1.5)),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                flex_shrink: 0.0,
                overflow: Overflow::clip(),
                ..default()
            },
            BackgroundColor(FRENCH.with_alpha(0.18)),
            BorderColor::all(FRENCH),
            tag,
        ))
        .with_children(|b| {
            let w = size * 1.25;
            for (k, angle) in [(0, 0.62f32), (1, -0.62f32)] {
                b.spawn((
                    SymbolStroke(k),
                    Node { position_type: PositionType::Absolute, width: px(w), height: px(1.5), ..default() },
                    UiTransform::from_rotation(Rot2::radians(angle)),
                    BackgroundColor(FRENCH),
                ));
            }
            b.spawn((
                SymbolStroke(2),
                Node { width: px(size * 0.26), height: px(size * 0.26), border_radius: BorderRadius::MAX, ..default() },
                BackgroundColor(FRENCH),
            ));
        });
}

/// One stroke of an [`arm_symbol`]: 0 and 1 the diagonals, 2 the ball.
#[derive(Component)]
pub struct SymbolStroke(pub u8);

/// Show the strokes for this arm in this colour.
pub fn paint_symbol<F1: bevy::ecs::query::QueryFilter, F2: bevy::ecs::query::QueryFilter>(
    frame: Entity,
    arm: Arm,
    color: Color,
    children: &Query<&Children>,
    strokes: &mut Query<(&SymbolStroke, &mut Node, &mut BackgroundColor), F1>,
    frames: &mut Query<(&mut BorderColor, &mut BackgroundColor), F2>,
) {
    if let Ok((mut border, mut bg)) = frames.get_mut(frame)
        && *border != BorderColor::all(color)
    {
        *border = BorderColor::all(color);
        bg.0 = color.with_alpha(0.16);
    }
    let Ok(kids) = children.get(frame) else {
        return;
    };
    for &k in kids {
        if let Ok((s, mut node, mut bg)) = strokes.get_mut(k) {
            let show = matches!((arm, s.0), (Arm::Infantry, 0 | 1) | (Arm::Cavalry, 0) | (Arm::Artillery, 2));
            let d = if show { Display::Flex } else { Display::None };
            if node.display != d {
                node.display = d;
            }
            if bg.0 != color {
                bg.0 = color;
            }
        }
    }
}

/// Marks the frame of an [`arm_symbol`].
#[derive(Component)]
pub struct ArmFrame;
