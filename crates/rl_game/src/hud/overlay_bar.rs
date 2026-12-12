//! The staff maps strip, on top of the survey map: six paper buttons, one
//! per overlay (see `crate::overlay`), and the legend of the one shown.
//!
//! Click a button to lay its map over the field; click it again to clear.
//! Resting the pointer on a button previews its map and gives its lore.
//! No keys: it is all mouse.

use super::{HudFonts, Lore, Tip, set_text, show, theme::*, widgets::PaperButton};
use crate::{
    GameSet, lore,
    overlay::{Kind, Overlays, srgb},
    sim_bridge::SimRes,
};
use bevy::{
    picking::{events::PointerClick, hover::Hovered},
    prelude::*,
};

pub fn plugin(app: &mut App) {
    app.add_observer(click).add_systems(Update, (hover, buttons, legend).chain().in_set(GameSet::Present));
}

#[derive(Component, Clone, Copy)]
struct OverlayButton(Kind);

#[derive(Component)]
struct ButtonLabel(Kind);

#[derive(Component)]
struct Legend;

#[derive(Component)]
struct LegendTitle;

#[derive(Component)]
struct LegendRow(usize);

#[derive(Component)]
struct LegendSwatch(usize);

#[derive(Component)]
struct LegendText(usize);

#[derive(Component)]
struct LegendNote;

/// Rows the legend can hold (the most any overlay has).
const ROWS: usize = 4;

/// The strip and its legend, as one paper panel (the survey map's caller
/// puts it above the map).
pub fn spawn(p: &mut ChildSpawnerCommands, f: &HudFonts, width: f32) {
    p.spawn((
        paper(Node { flex_direction: FlexDirection::Column, padding: UiRect::all(px(7)), width: px(width), ..default() }),
        Name::new("hud: staff maps"),
    ))
    .with_children(|panel| {
        panel.spawn((label(&f.title, "Staff Maps", 15.0, INK), Tip("Maps laid over the field by the staff. Click one to show it, again to clear it.".into())));
        panel
            .spawn(Node {
                display: Display::Grid,
                grid_template_columns: RepeatedGridTrack::flex(3, 1.0),
                column_gap: px(4),
                row_gap: px(4),
                margin: UiRect::top(px(4)),
                ..default()
            })
            .with_children(|g| {
                for k in Kind::ALL {
                    let entry = lore::entry(k.lore());
                    g.spawn((
                        Node {
                            padding: UiRect::axes(px(4), px(2)),
                            border: UiRect::all(px(1)),
                            border_radius: BorderRadius::all(px(3)),
                            justify_content: JustifyContent::Center,
                            ..default()
                        },
                        BackgroundColor(PAPER_HI),
                        BorderColor::all(RULE.with_alpha(0.7)),
                        Outline { width: px(1.5), offset: px(1), color: Color::NONE },
                        PaperButton::default(),
                        OverlayButton(k),
                        Tip(entry.map_or("", |e| e.title).into()),
                        Lore(k.lore()),
                        children![(label(&f.body, k.label(), 13.0, INK), ButtonLabel(k), Pickable::IGNORE)],
                    ));
                }
            });
        // The legend of the map shown.
        panel
            .spawn((Node { flex_direction: FlexDirection::Column, margin: UiRect::top(px(6)), display: Display::None, ..default() }, Legend))
            .with_children(|l| {
                l.spawn(rule());
                l.spawn((label(&f.title, "", 14.0, INK), LegendTitle));
                for i in 0..ROWS {
                    l.spawn((Node { flex_direction: FlexDirection::Row, align_items: AlignItems::Center, margin: UiRect::top(px(2)), ..default() }, LegendRow(i)))
                        .with_children(|r| {
                            r.spawn((
                                Node {
                                    width: px(14),
                                    height: px(10),
                                    flex_shrink: 0.0,
                                    margin: UiRect::right(px(6)),
                                    border: UiRect::all(px(1)),
                                    ..default()
                                },
                                BackgroundColor(Color::NONE),
                                BorderColor::all(RULE.with_alpha(0.8)),
                                LegendSwatch(i),
                            ));
                            r.spawn((label(&f.body, "", 12.0, INK), LegendText(i)));
                        });
                }
                l.spawn((label(&f.body, "", 11.0, INK_SOFT), LegendNote));
            });
    });
}

fn click(mut click: On<PointerClick>, buttons: Query<(&OverlayButton, &PaperButton)>, mut ov: ResMut<Overlays>) {
    let Ok((&OverlayButton(k), b)) = buttons.get(click.entity) else { return };
    click.propagate(false);
    if b.disabled {
        return;
    }
    ov.chosen = if ov.chosen == Some(k) { None } else { Some(k) };
    // The click settles it: stop previewing until the pointer moves on.
    ov.hover = None;
}

/// Resting on a button previews its map.
fn hover(buttons: Query<(&OverlayButton, &Hovered, &PaperButton), Changed<Hovered>>, mut ov: ResMut<Overlays>) {
    for (&OverlayButton(k), h, b) in &buttons {
        if h.get() && !b.disabled {
            ov.hover = Some(k);
        } else if ov.hover == Some(k) {
            ov.hover = None;
        }
    }
}

/// Pressed in when chosen, greyed when it has nothing to show here.
fn buttons(
    s: Option<Res<SimRes>>,
    ov: Res<Overlays>,
    mut q: Query<(&OverlayButton, &mut PaperButton, &mut BackgroundColor, &mut Tip)>,
    mut labels: Query<(&ButtonLabel, &mut TextColor)>,
) {
    let Some(s) = s else { return };
    for (&OverlayButton(k), mut b, mut bg, mut tip) in &mut q {
        let why = k.unavailable(&s.sim);
        let on = ov.chosen == Some(k) || ov.auto == Some(k);
        let disabled = why.is_some();
        if b.on != on || b.disabled != disabled {
            b.on = on;
            b.disabled = disabled;
        }
        let c = if on { PAPER_DEEP } else { PAPER_HI };
        if bg.0 != c {
            bg.0 = c;
        }
        let title = lore::entry(k.lore()).map_or("", |e| e.title);
        let want = match why {
            Some(w) => format!("{title}\n{w}"),
            None if ov.auto == Some(k) && ov.chosen != Some(k) => format!("{title}\nShown for what you are doing now"),
            None => title.to_string(),
        };
        if tip.0 != want {
            tip.0 = want;
        }
        for (l, mut tc) in &mut labels {
            if l.0 == k {
                let c = if disabled { INK_FAINT } else { INK };
                if tc.0 != c {
                    tc.0 = c;
                }
            }
        }
    }
}

/// The legend: the shown map's name, what its colours mean, and its tip.
fn legend(
    ov: Res<Overlays>,
    s: Option<Res<SimRes>>,
    mut nodes: Query<(&mut Node, Option<&LegendRow>), Or<(With<Legend>, With<LegendRow>)>>,
    mut swatches: Query<(&LegendSwatch, &mut BackgroundColor)>,
    mut texts: Query<(&mut Text, Option<&LegendText>, Has<LegendTitle>, Has<LegendNote>)>,
    mut last: Local<Option<Option<Kind>>>,
) {
    let Some(s) = s else { return };
    let shown = ov.shown().filter(|k| k.unavailable(&s.sim).is_none());
    if *last == Some(shown) {
        return;
    }
    *last = Some(shown);
    let rows = shown.map_or(&[][..], |k| k.legend());
    for (mut n, row) in &mut nodes {
        match row {
            None => show(&mut n, shown.is_some()),
            Some(r) => show(&mut n, r.0 < rows.len()),
        }
    }
    for (sw, mut bg) in &mut swatches {
        if let Some((c, _)) = rows.get(sw.0) {
            bg.0 = srgb(*c).with_alpha(0.85);
        }
    }
    let entry = shown.and_then(|k| lore::entry(k.lore()));
    for (mut t, row, title, note) in &mut texts {
        if title {
            set_text(&mut t, entry.map_or("", |e| e.title));
        } else if note {
            set_text(&mut t, entry.map_or("", |e| e.tip));
        } else if let Some(r) = row {
            set_text(&mut t, rows.get(r.0).map_or("", |(_, w)| *w));
        }
    }
}
