//! The handbook as a book on the table: a leather-bound octavo of 1809 laid
//! open over the field (or the main menu), two pages at a time, with running
//! heads, folios, catchwords, thumb tabs on the fore-edge for the chapters,
//! and leaves that turn when you click a page, a tab or a link, or roll the
//! wheel. The words come from [`crate::handbook`].
//!
//! F1 opens and closes it; F1 over anything the handbook explains opens it at
//! that page (see `tooltip`). Esc closes it. While it is open the clock
//! stops (`screens::hold_clock`).
//!
//! A turn is drawn as the leaf lifting from the fore-edge and folding to the
//! spine, then coming down on the other side: a clipped copy of the page,
//! narrowing and then widening, shaded as it rises.

use super::{HudFonts, screens::HelpOpen, theme::*};
use crate::{
    Launch,
    handbook::{self, CHAPTERS, ENTRIES, Entry, HoveredLore, KEYS},
};
use bevy::{input::mouse::AccumulatedMouseScroll, picking::events::PointerClick, prelude::*, text::LineHeight};

pub fn plugin(app: &mut App) {
    app.init_resource::<BookState>()
        .init_resource::<HoveredLore>()
        .add_systems(Startup, open_at_launch)
        .add_systems(Update, (keys, sync, wheel, turn).chain().run_if(resource_exists::<HudFonts>))
        .add_observer(on_click);
}

const PAGE_W: f32 = 470.0;
const PAGE_H: f32 = 620.0;
/// Seconds for one turn of a leaf (both halves).
const TURN_SECS: f32 = 0.55;

const LEATHER: Color = Color::srgb(0.30, 0.17, 0.10);
const LEATHER_DARK: Color = Color::srgb(0.20, 0.11, 0.06);
const PAGE: Color = Color::srgb(0.945, 0.910, 0.815);
const PAGE_EDGE: Color = Color::srgb(0.86, 0.81, 0.69);
const LINK: Color = Color::srgb(0.45, 0.13, 0.08);

/// One page of the book.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Leaf {
    /// The marbled paste-down inside the front board.
    Endpaper,
    Title,
    Contents,
    Reader,
    /// An entry, by its index in [`ENTRIES`].
    Entry(usize),
    Blank,
}

/// The pages in order, an even number of them: page 2s is the left of
/// spread s, 2s + 1 its right.
fn leaves() -> Vec<Leaf> {
    let mut v = vec![Leaf::Endpaper, Leaf::Title, Leaf::Contents, Leaf::Reader];
    for c in CHAPTERS {
        for k in c.entries {
            if let Some(i) = ENTRIES.iter().position(|e| e.key == *k) {
                v.push(Leaf::Entry(i));
            }
        }
    }
    if v.len() % 2 == 1 {
        v.push(Leaf::Blank);
    }
    v
}

/// The page an entry is printed on.
fn page_of(key: &str) -> Option<usize> {
    leaves().iter().position(|l| matches!(l, Leaf::Entry(i) if ENTRIES[*i].key == key))
}

fn spreads() -> usize {
    leaves().len() / 2
}

#[derive(Resource, Default)]
pub struct BookState {
    /// The spread lying open (kept while the book is shut).
    spread: usize,
    /// Turn to this spread when the book is next built or now.
    want: Option<usize>,
    turn: Option<Turn>,
}

impl BookState {
    /// Open the book at this entry's page.
    pub fn open_at(&mut self, key: &str) {
        if let Some(p) = page_of(key) {
            self.spread = p / 2;
        }
    }
}

#[derive(Clone, Copy)]
struct Turn {
    from: usize,
    to: usize,
    t: f32,
    /// Which half has been set up (0 none, 1 lifting, 2 falling).
    phase: u8,
}

#[derive(Component)]
struct BookRoot;
#[derive(Component)]
struct BookBody;
#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum Slot {
    Left,
    Right,
}
/// The leaf being turned (clips a copy of a page).
#[derive(Component)]
struct Turner;
#[derive(Component)]
struct TurnerShade;
#[derive(Component)]
struct Folio;
#[derive(Component)]
struct ThumbTab(usize);

/// What a click on this part of the book does.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
enum BookAct {
    Prev,
    Next,
    /// Turn to the spread holding this page.
    Page(usize),
    Close,
    /// Eat the click (the boards, so a click there does not close the book).
    Swallow,
}

/// `--handbook KEY`: open the book at an entry at start (for screenshots).
fn open_at_launch(launch: Option<Res<Launch>>, mut book: ResMut<BookState>, mut open: ResMut<HelpOpen>) {
    let Some(key) = launch.and_then(|l| l.handbook.clone()) else { return };
    open.0 = true;
    if let Ok(s) = key.parse::<usize>() {
        book.spread = s.min(spreads() - 1);
    } else {
        book.open_at(&key);
    }
}

/// F1 opens the book (at the page of what is under the pointer) and shuts
/// it; Esc shuts it.
fn keys(keys: Res<ButtonInput<KeyCode>>, hovered: Res<HoveredLore>, mut open: ResMut<HelpOpen>, mut book: ResMut<BookState>) {
    if keys.just_pressed(KeyCode::F1) {
        if open.0 {
            open.0 = false;
        } else {
            open.0 = true;
            if let Some(k) = hovered.0 {
                book.open_at(k);
            }
        }
    }
    if keys.just_pressed(KeyCode::Escape) && open.0 {
        open.0 = false;
    }
}

/// Build the book when it opens, take it away when it shuts.
fn sync(
    mut commands: Commands,
    open: Res<HelpOpen>,
    roots: Query<Entity, With<BookRoot>>,
    fonts: Res<HudFonts>,
    mut book: ResMut<BookState>,
) {
    let have = !roots.is_empty();
    if !open.0 {
        if have {
            for e in &roots {
                commands.entity(e).despawn();
            }
            book.turn = None;
        }
        return;
    }
    if !have {
        if let Some(w) = book.want.take() {
            book.spread = w;
        }
        book.turn = None;
        build(&mut commands, &fonts, book.spread);
    }
}

fn wheel(
    scroll: Res<AccumulatedMouseScroll>,
    open: Res<HelpOpen>,
    mut book: ResMut<BookState>,
    mut rest: Local<f32>,
    time: Res<Time<Real>>,
) {
    *rest -= time.delta_secs();
    if !open.0 || scroll.delta.y == 0.0 || *rest > 0.0 {
        return;
    }
    let s = book.spread;
    let to = if scroll.delta.y < 0.0 { (s + 1).min(spreads() - 1) } else { s.saturating_sub(1) };
    start_turn(&mut book, to);
    *rest = 0.25;
}

fn start_turn(book: &mut BookState, to: usize) {
    if book.turn.is_some() {
        book.want = Some(to);
        return;
    }
    if to == book.spread {
        return;
    }
    book.turn = Some(Turn { from: book.spread, to, t: 0.0, phase: 0 });
}

fn on_click(
    mut click: On<PointerClick>,
    acts: Query<&BookAct>,
    mut book: ResMut<BookState>,
    mut open: ResMut<HelpOpen>,
) {
    let Ok(&act) = acts.get(click.entity) else {
        return;
    };
    click.propagate(false);
    let target = book.want.or(book.turn.map(|t| t.to)).unwrap_or(book.spread);
    match act {
        BookAct::Prev => start_turn(&mut book, target.saturating_sub(1)),
        BookAct::Next => start_turn(&mut book, (target + 1).min(spreads() - 1)),
        BookAct::Page(p) => start_turn(&mut book, p / 2),
        BookAct::Close => open.0 = false,
        BookAct::Swallow => {}
    }
}

fn ease(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Run the turn of a leaf: set up each half, move the leaf, and finish.
#[allow(clippy::too_many_arguments)]
fn turn(
    mut commands: Commands,
    time: Res<Time<Real>>,
    fonts: Res<HudFonts>,
    windows: Query<&Window>,
    mut book: ResMut<BookState>,
    slots: Query<(Entity, &Slot)>,
    body: Query<Entity, With<BookBody>>,
    mut turners: Query<(Entity, &mut Node), With<Turner>>,
    mut shades: Query<&mut BackgroundColor, With<TurnerShade>>,
    mut folios: Query<&mut Text, With<Folio>>,
    mut tabs: Query<(&ThumbTab, &mut BackgroundColor, &mut Node), (Without<Turner>, Without<TurnerShade>)>,
    mut roots: Query<&mut UiTransform, With<BookRoot>>,
    sounds: Option<Res<crate::sound::Sounds>>,
    sound: Res<crate::sound::SoundState>,
) {
    // Fit the book to the window.
    if let Ok(win) = windows.single() {
        let s = ((win.height() - 24.0) / (PAGE_H + 96.0)).min((win.width() - 40.0) / (2.0 * PAGE_W + 90.0)).min(1.25).max(0.4);
        for mut t in &mut roots {
            if (t.scale.x - s).abs() > 1e-3 {
                t.scale = Vec2::splat(s);
            }
        }
    }
    let Ok(body) = body.single() else { return };
    let book_leaves = leaves();
    let shown = book.turn.map_or(book.spread, |t| t.to);
    for mut t in &mut folios {
        let s = if shown == 0 { "The title page".to_string() } else { format!("Pages {} and {} of {}", shown * 2, shown * 2 + 1, book_leaves.len() - 1) };
        if t.0 != s {
            t.0 = s;
        }
    }
    let chapter = chapter_at(&book_leaves, shown);
    for (tab, mut bg, mut node) in &mut tabs {
        let on = Some(tab.0) == chapter;
        let want = if on { PAGE } else { PAGE_EDGE };
        if bg.0 != want {
            bg.0 = want;
            node.width = px(if on { 40.0 } else { 32.0 });
        }
    }
    let Some(mut tr) = book.turn else {
        if let Some(w) = book.want.take() {
            start_turn(&mut book, w);
        }
        return;
    };
    let fwd = tr.to > tr.from;
    let fill = |commands: &mut Commands, which: Slot, page: usize| {
        for (e, s) in &slots {
            if *s == which {
                commands.entity(e).despawn_children().with_children(|p| page_node(p, &fonts, &book_leaves, page, which == Slot::Left));
            }
        }
    };
    let spawn_turner = |commands: &mut Commands, page: usize, left_half: bool, w: f32| {
        // The leaf: clipped to its width, its page pinned to the spine side.
        commands.entity(body).with_children(|b| {
            b.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    top: px(0),
                    height: px(PAGE_H),
                    width: px(w),
                    left: px(if left_half { PAGE_W - w } else { PAGE_W }),
                    overflow: Overflow::clip(),
                    ..default()
                },
                BoxShadow::new(Color::srgba(0.0, 0.0, 0.0, 0.35), px(0), px(0), px(0), px(14)),
                Turner,
                Pickable::IGNORE,
                GlobalZIndex(960),
            ))
            .with_children(|t| {
                t.spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        top: px(0),
                        width: px(PAGE_W),
                        height: px(PAGE_H),
                        left: if left_half { Val::Auto } else { px(0) },
                        right: if left_half { px(0) } else { Val::Auto },
                        ..default()
                    },
                    Pickable::IGNORE,
                ))
                .with_children(|p| page_node(p, &fonts, &book_leaves, page, left_half));
                t.spawn((
                    Node { position_type: PositionType::Absolute, top: px(0), bottom: px(0), left: px(0), right: px(0), ..default() },
                    BackgroundColor(Color::NONE),
                    TurnerShade,
                    Pickable::IGNORE,
                ));
            });
        });
    };
    if tr.phase == 0 {
        if let Some(sounds) = &sounds
            && !sound.muted
        {
            commands.spawn((AudioPlayer(sounds.page.clone()), PlaybackSettings::DESPAWN.with_volume(bevy::audio::Volume::Linear(0.8))));
        }
        // Uncover what lies beneath the leaf being lifted.
        if fwd {
            fill(&mut commands, Slot::Right, tr.to * 2 + 1);
            spawn_turner(&mut commands, tr.from * 2 + 1, false, PAGE_W);
        } else {
            fill(&mut commands, Slot::Left, tr.to * 2);
            spawn_turner(&mut commands, tr.from * 2, true, PAGE_W);
        }
        tr.phase = 1;
        book.turn = Some(tr);
        return;
    }
    tr.t += time.delta_secs() / TURN_SECS;
    if tr.phase == 1 && tr.t >= 0.5 {
        for (e, _) in &turners {
            commands.entity(e).despawn();
        }
        if fwd {
            spawn_turner(&mut commands, tr.to * 2, true, 0.0);
        } else {
            spawn_turner(&mut commands, tr.to * 2 + 1, false, 0.0);
        }
        tr.phase = 2;
        book.turn = Some(tr);
        return;
    }
    if tr.t >= 1.0 {
        for (e, _) in &turners {
            commands.entity(e).despawn();
        }
        if fwd {
            fill(&mut commands, Slot::Left, tr.to * 2);
        } else {
            fill(&mut commands, Slot::Right, tr.to * 2 + 1);
        }
        book.spread = tr.to;
        book.turn = None;
        return;
    }
    // Lifting: the leaf narrows toward the spine; falling: it widens away.
    let (w, dark) = if tr.phase == 1 {
        let k = ease(tr.t / 0.5);
        (PAGE_W * (1.0 - k), 0.32 * k)
    } else {
        let k = ease((tr.t - 0.5) / 0.5);
        (PAGE_W * k, 0.32 * (1.0 - k))
    };
    // Phase 1 forward and phase 2 backward lie on the right half.
    let right_half = (tr.phase == 1) == fwd;
    for (_, mut node) in &mut turners {
        node.width = px(w);
        node.left = px(if right_half { PAGE_W } else { PAGE_W - w });
    }
    for mut bg in &mut shades {
        bg.0 = Color::srgba(0.12, 0.07, 0.03, dark);
    }
    book.turn = Some(tr);
}

/// The chapter (index) of a spread: that of its right page, else its left.
fn chapter_at(book: &[Leaf], spread: usize) -> Option<usize> {
    [spread * 2 + 1, spread * 2].iter().find_map(|&p| match book.get(p) {
        Some(Leaf::Entry(i)) => CHAPTERS.iter().position(|c| c.entries.contains(&ENTRIES[*i].key)),
        _ => None,
    })
}

fn build(commands: &mut Commands, f: &HudFonts, spread: usize) {
    let book = leaves();
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: px(0),
                right: px(0),
                top: px(0),
                bottom: px(0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(BACKDROP),
            GlobalZIndex(900),
            BookAct::Close,
            Name::new("hud: handbook"),
        ))
        .with_children(|root| {
            root.spawn((
                Node { flex_direction: FlexDirection::Column, align_items: AlignItems::Center, ..default() },
                UiTransform::default(),
                BookRoot,
                BookAct::Swallow,
            ))
            .with_children(|col| {
                // The boards.
                col.spawn((
                    Node {
                        flex_direction: FlexDirection::Row,
                        padding: UiRect::new(px(16), px(16), px(14), px(16)),
                        border: UiRect::all(px(2)),
                        border_radius: BorderRadius::all(px(8)),
                        ..default()
                    },
                    BackgroundColor(LEATHER),
                    BorderColor::all(LEATHER_DARK),
                    BoxShadow::new(Color::srgba(0.0, 0.0, 0.0, 0.6), px(0), px(10), px(4), px(28)),
                ))
                .with_children(|boards| {
                    // Page edges (the thickness of the book block), then the pages.
                    boards
                        .spawn((
                            Node {
                                width: px(PAGE_W * 2.0),
                                height: px(PAGE_H),
                                flex_direction: FlexDirection::Row,
                                border: UiRect::new(px(3), px(3), px(1), px(4)),
                                ..default()
                            },
                            BorderColor::all(PAGE_EDGE),
                            BookBody,
                        ))
                        .with_children(|pages| {
                            for (slot, page) in [(Slot::Left, spread * 2), (Slot::Right, spread * 2 + 1)] {
                                pages
                                    .spawn((
                                        Node { width: px(PAGE_W), height: px(PAGE_H), ..default() },
                                        slot,
                                        if slot == Slot::Left { BookAct::Prev } else { BookAct::Next },
                                    ))
                                    .with_children(|p| page_node(p, f, &book, page, slot == Slot::Left));
                            }
                            // The spine's shadow, over both pages.
                            pages.spawn((
                                Node {
                                    position_type: PositionType::Absolute,
                                    left: px(PAGE_W - 30.0),
                                    width: px(60.0),
                                    top: px(0),
                                    bottom: px(0),
                                    ..default()
                                },
                                BackgroundGradient::from(LinearGradient::new(
                                    LinearGradient::TO_RIGHT,
                                    vec![
                                        ColorStop::new(Color::srgba(0.25, 0.15, 0.05, 0.0), percent(0)),
                                        ColorStop::new(Color::srgba(0.25, 0.15, 0.05, 0.28), percent(50)),
                                        ColorStop::new(Color::srgba(0.25, 0.15, 0.05, 0.0), percent(100)),
                                    ],
                                )),
                                GlobalZIndex(955),
                                Pickable::IGNORE,
                            ));
                        });
                    // Thumb tabs on the fore-edge, one a chapter.
                    boards
                        .spawn(Node {
                            position_type: PositionType::Absolute,
                            left: percent(100),
                            top: px(34),
                            flex_direction: FlexDirection::Column,
                            row_gap: px(4),
                            ..default()
                        })
                        .with_children(|tabs| {
                            for (i, c) in CHAPTERS.iter().enumerate() {
                                let first = c.entries.first().and_then(|k| page_of(k)).unwrap_or(0);
                                tabs.spawn((
                                    Node {
                                        width: px(32),
                                        height: px(52),
                                        justify_content: JustifyContent::Center,
                                        align_items: AlignItems::Center,
                                        border: UiRect::new(px(0), px(1), px(1), px(1)),
                                        border_radius: BorderRadius::right(px(5)),
                                        ..default()
                                    },
                                    BackgroundColor(PAGE_EDGE),
                                    BorderColor::all(RULE.with_alpha(0.7)),
                                    ThumbTab(i),
                                    BookAct::Page(first),
                                    super::card::Hoverable,
                                    super::Tip(format!("Chapter {}. {}", c.numeral, c.title)),
                                ))
                                .with_children(|t| {
                                    t.spawn((label(&f.title, c.numeral, 13.0, INK), Pickable::IGNORE));
                                });
                            }
                        });
                });
                // Beneath the book: turn back, where we are, shut it, turn over.
                col.spawn(Node {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::Center,
                    column_gap: px(14),
                    margin: UiRect::top(px(12)),
                    ..default()
                })
                .with_children(|bar| {
                    let button = |bar: &mut ChildSpawnerCommands, text: &str, act: BookAct, tip: &str| {
                        bar.spawn((
                            paper(Node { padding: UiRect::axes(px(14), px(4)), ..default() }),
                            act,
                            super::card::Hoverable,
                            super::Tip(tip.into()),
                        ))
                        .with_children(|b| {
                            b.spawn((label(&f.title, text, 16.0, INK), Pickable::IGNORE));
                        });
                    };
                    button(bar, "‹  Turn back", BookAct::Prev, "Or click the left-hand page, or roll the wheel");
                    bar.spawn((paper(Node { padding: UiRect::axes(px(12), px(5)), ..default() }), Pickable::IGNORE)).with_children(|b| {
                        b.spawn((italic(f, "", 14.0, INK_SOFT), Folio));
                    });
                    button(bar, "Shut the book", BookAct::Close, "F1 or Esc also shuts it");
                    button(bar, "Turn over  ›", BookAct::Next, "Or click the right-hand page, or roll the wheel");
                });
            });
        });
}

/// Body text, set in Garamond.
fn body(f: &HudFonts, s: impl Into<String>, size: f32, color: Color) -> impl Bundle {
    (Text::new(s), font(&f.body, size), TextColor(color), LineHeight::RelativeToFont(1.32), Pickable::IGNORE)
}

fn italic(f: &HudFonts, s: impl Into<String>, size: f32, color: Color) -> impl Bundle {
    (
        Text::new(s),
        TextFont { style: bevy::text::FontStyle::Italic, ..font(&f.body, size) },
        TextColor(color),
        LineHeight::RelativeToFont(1.3),
        Pickable::IGNORE,
    )
}

fn centred() -> Node {
    Node { align_self: AlignSelf::Center, ..default() }
}

fn ornament(p: &mut ChildSpawnerCommands, f: &HudFonts, glyph: &str) {
    p.spawn((body(f, glyph, 18.0, RULE), Node { align_self: AlignSelf::Center, margin: UiRect::vertical(px(4)), ..default() }));
}

/// A paragraph with a raised initial in the title face.
fn paragraph(p: &mut ChildSpawnerCommands, f: &HudFonts, text: &str) {
    // The initial takes any opening quote with it.
    let at = text.char_indices().find(|(_, c)| c.is_alphanumeric()).map_or(0, |(i, c)| i + c.len_utf8());
    let (first, rest) = text.split_at(at);
    p.spawn((
        Text::default(),
        font(&f.body, 16.0),
        TextColor(INK),
        LineHeight::RelativeToFont(1.32),
        TextLayout::justify(Justify::Justified),
        Pickable::IGNORE,
    ))
    .with_children(|t| {
        t.spawn((TextSpan::new(first), font(&f.title, 27.0), TextColor(LINK)));
        t.spawn((TextSpan::new(rest), font(&f.body, 16.0), TextColor(INK)));
    });
}

fn section_head(p: &mut ChildSpawnerCommands, f: &HudFonts, s: &str) {
    p.spawn((label(&f.title, s, 13.0, INK_SOFT), Node { margin: UiRect::new(px(0), px(0), px(8), px(1)), ..default() }, Pickable::IGNORE));
}

/// A link to another page: turns to it, shows its tip on hover.
fn link(p: &mut ChildSpawnerCommands, f: &HudFonts, text: &str, page: usize, key: Option<&'static str>) {
    let mut e = p.spawn((
        Node { border: UiRect::bottom(px(1)), ..default() },
        BorderColor::all(LINK.with_alpha(0.45)),
        BookAct::Page(page),
        super::card::Hoverable,
    ));
    if let Some(k) = key {
        e.insert(super::Tip(handbook::tip(k).into()));
    }
    e.with_children(|l| {
        l.spawn((Text::new(text), TextFont { style: bevy::text::FontStyle::Italic, ..font(&f.body, 14.0) }, TextColor(LINK), Pickable::IGNORE));
    });
}

/// The running head over a page: folio outside, chapter in the middle.
fn running_head(p: &mut ChildSpawnerCommands, f: &HudFonts, left: bool, folio: usize, head: &str) {
    p.spawn(Node { flex_direction: FlexDirection::Row, justify_content: JustifyContent::SpaceBetween, width: percent(100), ..default() })
        .with_children(|r| {
            let n = (label(&f.body, folio.to_string(), 13.0, INK_SOFT), Node { width: px(40), ..default() }, Pickable::IGNORE);
            let gap = || (Node { width: px(40), ..default() }, Pickable::IGNORE);
            if left {
                r.spawn(n);
            } else {
                r.spawn(gap());
            }
            r.spawn((label(&f.title, head.to_uppercase(), 11.0, INK_SOFT), Pickable::IGNORE));
            if left {
                r.spawn(gap());
            } else {
                r.spawn((
                    label(&f.body, folio.to_string(), 13.0, INK_SOFT),
                    Node { width: px(40), ..default() },
                    TextLayout::justify(Justify::Right),
                    Pickable::IGNORE,
                ));
            }
        });
    p.spawn((
        Node { width: percent(100), height: px(3), border: UiRect::vertical(px(0.75)), margin: UiRect::new(px(0), px(0), px(3), px(8)), ..default() },
        BorderColor::all(INK_SOFT.with_alpha(0.7)),
        Pickable::IGNORE,
    ));
}

/// The catchword at the foot: the first word of the next page.
fn catchword(p: &mut ChildSpawnerCommands, f: &HudFonts, book: &[Leaf], page: usize) {
    let word = match book.get(page + 1) {
        Some(Leaf::Entry(i)) => {
            let e = &ENTRIES[*i];
            if CHAPTERS.iter().any(|c| c.entries.first() == Some(&e.key)) { "CHAP." } else { e.title.split(' ').next().unwrap_or("") }
        }
        Some(Leaf::Reader) => "TO",
        _ => "",
    };
    p.spawn((Node { flex_grow: 1.0, ..default() }, Pickable::IGNORE));
    p.spawn((label(&f.body, word, 13.0, INK_SOFT), Node { align_self: AlignSelf::FlexEnd, ..default() }, Pickable::IGNORE));
}

/// One printed page.
fn page_node(p: &mut ChildSpawnerCommands, f: &HudFonts, book: &[Leaf], page: usize, left: bool) {
    let leaf = book.get(page).copied().unwrap_or(Leaf::Blank);
    let (inner, outer) = (px(44), px(38));
    let mut e = p.spawn((
        Node {
            width: px(PAGE_W),
            height: px(PAGE_H),
            flex_direction: FlexDirection::Column,
            padding: if left { UiRect::new(outer, inner, px(26), px(22)) } else { UiRect::new(inner, outer, px(26), px(22)) },
            overflow: Overflow::clip(),
            ..default()
        },
        BackgroundColor(if leaf == Leaf::Endpaper { Color::srgb(0.47, 0.25, 0.18) } else { PAGE }),
    ));
    // Age at the outer edge of the page: a faint foxing tone.
    let tone = Color::srgba(0.62, 0.48, 0.25, 0.16);
    e.insert(BackgroundGradient::from(LinearGradient::new(
        if left { LinearGradient::TO_LEFT } else { LinearGradient::TO_RIGHT },
        vec![ColorStop::new(Color::NONE, percent(70)), ColorStop::new(tone, percent(100))],
    )));
    e.with_children(|pg| match leaf {
        Leaf::Endpaper => endpaper(pg, f),
        Leaf::Title => title_page(pg, f),
        Leaf::Contents => contents(pg, f, page),
        Leaf::Reader => reader(pg, f, book, page),
        Leaf::Entry(i) => entry_page(pg, f, book, page, left, &ENTRIES[i]),
        Leaf::Blank => {
            pg.spawn((Node { flex_grow: 1.0, ..default() }, Pickable::IGNORE));
            ornament(pg, f, "❦");
            pg.spawn((italic(f, "Notes", 14.0, INK_FAINT), centred()));
            pg.spawn((Node { flex_grow: 1.0, ..default() }, Pickable::IGNORE));
        }
    });
}

fn endpaper(p: &mut ChildSpawnerCommands, f: &HudFonts) {
    // Marbling: soft blots of colour over the brown.
    let blot = |x: f32, y: f32, c: Color| {
        Gradient::Radial(RadialGradient::new(
            UiPosition::new(Vec2::new(-0.5 + x, -0.5 + y), px(0), px(0)),
            RadialGradientShape::FarthestCorner,
            vec![ColorStop::new(c, percent(0)), ColorStop::new(c.with_alpha(0.0), percent(38))],
        ))
    };
    p.spawn((
        Node { position_type: PositionType::Absolute, left: px(0), right: px(0), top: px(0), bottom: px(0), ..default() },
        BackgroundGradient(vec![
            blot(0.2, 0.15, Color::srgba(0.20, 0.27, 0.45, 0.55)),
            blot(0.8, 0.35, Color::srgba(0.75, 0.55, 0.25, 0.45)),
            blot(0.35, 0.6, Color::srgba(0.55, 0.12, 0.10, 0.55)),
            blot(0.75, 0.85, Color::srgba(0.20, 0.27, 0.45, 0.5)),
            blot(0.1, 0.9, Color::srgba(0.75, 0.55, 0.25, 0.4)),
        ]),
        Pickable::IGNORE,
    ));
    p.spawn((Node { flex_grow: 1.0, ..default() }, Pickable::IGNORE));
    // The bookplate.
    p.spawn((
        Node {
            align_self: AlignSelf::Center,
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            padding: UiRect::axes(px(26), px(16)),
            border: UiRect::all(px(3)),
            ..default()
        },
        BackgroundColor(PAGE),
        BorderColor::all(INK_SOFT),
        BoxShadow::new(Color::srgba(0.0, 0.0, 0.0, 0.3), px(1), px(2), px(0), px(4)),
        Pickable::IGNORE,
    ))
    .with_children(|b| {
        b.spawn((label(&f.title, "Ex Libris", 20.0, INK), Pickable::IGNORE));
        ornament(b, f, "☙  ❧");
        b.spawn(italic(f, "an officer of the line,", 14.0, INK_SOFT));
        b.spawn(italic(f, "newly come to the army", 14.0, INK_SOFT));
    });
    p.spawn((Node { flex_grow: 1.2, ..default() }, Pickable::IGNORE));
}

fn title_page(p: &mut ChildSpawnerCommands, f: &HudFonts) {
    p.spawn((Node { height: px(36), ..default() }, Pickable::IGNORE));
    p.spawn((label(&f.title, "A", 18.0, INK), centred(), Pickable::IGNORE));
    p.spawn((label(&f.title, "HANDBOOK", 44.0, INK), centred(), Pickable::IGNORE));
    p.spawn((italic(f, "for the", 16.0, INK), centred()));
    p.spawn((label(&f.title, "Officer newly arrived", 24.0, INK), centred(), Pickable::IGNORE));
    p.spawn((italic(f, "at the", 16.0, INK), centred()));
    p.spawn((label(&f.title, "Army in the Field", 24.0, INK), centred(), Pickable::IGNORE));
    p.spawn((
        Node { width: percent(40), height: px(1), align_self: AlignSelf::Center, margin: UiRect::vertical(px(14)), ..default() },
        BackgroundColor(INK_SOFT),
        Pickable::IGNORE,
    ));
    p.spawn((
        italic(
            f,
            "Being a short Account of the Arms, the Drill, and the Manner of making War in the Year 1809; with Notes upon the Orders of this Field, and the Keys whereby they are given.",
            15.0,
            INK,
        ),
        TextLayout::justify(Justify::Center),
        Node { margin: UiRect::horizontal(px(18)), ..default() },
    ));
    p.spawn((Node { flex_grow: 1.0, ..default() }, Pickable::IGNORE));
    ornament(p, f, "❦");
    p.spawn((Node { flex_grow: 1.0, ..default() }, Pickable::IGNORE));
    p.spawn((label(&f.title, "Printed for the Use of the Army", 14.0, INK), centred(), Pickable::IGNORE));
    p.spawn((label(&f.title, "MDCCCIX", 16.0, INK), centred(), Pickable::IGNORE));
}

fn contents(p: &mut ChildSpawnerCommands, f: &HudFonts, page: usize) {
    running_head(p, f, true, page, "Contents");
    p.spawn((label(&f.title, "Contents", 26.0, INK), centred(), Pickable::IGNORE));
    ornament(p, f, "❧");
    for c in CHAPTERS {
        let first = c.entries.first().and_then(|k| page_of(k)).unwrap_or(0);
        p.spawn((
            Node { flex_direction: FlexDirection::Row, align_items: AlignItems::FlexEnd, margin: UiRect::top(px(7)), ..default() },
            BookAct::Page(first),
            super::card::Hoverable,
            super::Tip(c.entries.iter().filter_map(|k| handbook::entry(k)).map(|e| e.title).collect::<Vec<_>>().join(" · ")),
        ))
        .with_children(|r| {
            r.spawn((label(&f.title, format!("Chap. {}.", c.numeral), 14.0, INK_SOFT), Node { width: px(92), flex_shrink: 0.0, ..default() }, Pickable::IGNORE));
            r.spawn((body(f, c.title, 16.0, INK), Node { flex_shrink: 0.0, ..default() }));
            // Dot leaders.
            r.spawn((
                Node { flex_grow: 1.0, flex_basis: px(0), min_width: px(0), height: px(18), overflow: Overflow::clip(), margin: UiRect::horizontal(px(6)), ..default() },
                Pickable::IGNORE,
            ))
            .with_children(|d| {
                d.spawn((
                    label(&f.body, ". ".repeat(80), 14.0, INK_FAINT),
                    TextLayout::new(Justify::Left, LineBreak::NoWrap),
                    Node { position_type: PositionType::Absolute, left: px(0), top: px(0), ..default() },
                    Pickable::IGNORE,
                ));
            });
            r.spawn((body(f, first.to_string(), 15.0, INK), Node { flex_shrink: 0.0, ..default() }));
        });
    }
    p.spawn((Node { flex_grow: 1.0, ..default() }, Pickable::IGNORE));
    p.spawn((
        italic(f, "Click a chapter to turn to it, or a tab on the fore-edge of the book.", 13.0, INK_SOFT),
        TextLayout::justify(Justify::Center),
    ));
}

fn reader(p: &mut ChildSpawnerCommands, f: &HudFonts, book: &[Leaf], page: usize) {
    running_head(p, f, false, page, "To the Reader");
    p.spawn((label(&f.title, "To the Reader", 24.0, INK), centred(), Pickable::IGNORE));
    ornament(p, f, "❧");
    paragraph(
        p,
        f,
        "This little book is meant to be read in the field, by an officer who knows his duty but not yet the war he is come to. Each article says first how a thing serves in the field before you, and then what it was in the wars of the Revolution and the Empire.",
    );
    section_head(p, f, "How to use it");
    for line in [
        "Rest the pointer on anything on the papers or the field, and a note appears. Where the note has an article in this book, its first line follows in a softer ink, with the title of the article beneath.",
        "Press F1 while the pointer rests there, and the book opens at that article.",
        "Click the right-hand page, or roll the wheel, to turn over; the left-hand page to turn back. The tabs on the fore-edge go to each chapter, and words in red go to other articles.",
        "While the book is open the clock stands still. F1 or Esc shuts it.",
    ] {
        p.spawn((
            Node { flex_direction: FlexDirection::Row, column_gap: px(8), margin: UiRect::top(px(3)), ..default() },
            Pickable::IGNORE,
        ))
        .with_children(|r| {
            r.spawn((body(f, "·", 15.0, RULE), Node { flex_shrink: 0.0, ..default() }));
            r.spawn((body(f, line, 15.0, INK), TextLayout::justify(Justify::Justified)));
        });
    }
    catchword(p, f, book, page);
}

fn entry_page(p: &mut ChildSpawnerCommands, f: &HudFonts, book: &[Leaf], page: usize, left: bool, e: &'static Entry) {
    let chapter = handbook::chapter_of(e.key);
    running_head(p, f, left, page, chapter.map_or("", |c| c.title));
    if let Some(c) = chapter.filter(|c| c.entries.first() == Some(&e.key)) {
        p.spawn((label(&f.title, format!("Chapter {}.", c.numeral), 15.0, INK_SOFT), centred(), Pickable::IGNORE));
        p.spawn((label(&f.title, c.title, 25.0, INK), centred(), Pickable::IGNORE));
        ornament(p, f, "❦");
    }
    if e.key == "keys" {
        keys_page(p, f, book, page);
        return;
    }
    p.spawn((label(&f.title, e.title, 20.0, INK), centred(), Pickable::IGNORE));
    p.spawn((
        italic(f, e.tip, 14.0, INK_SOFT),
        TextLayout::justify(Justify::Center),
        Node { margin: UiRect::new(px(10), px(10), px(3), px(2)), ..default() },
    ));
    section_head(p, f, "In the Field");
    paragraph(p, f, e.game);
    section_head(p, f, "In History");
    paragraph(p, f, e.period);
    if !e.see.is_empty() {
        p.spawn((
            Node { flex_direction: FlexDirection::Row, flex_wrap: FlexWrap::Wrap, column_gap: px(8), row_gap: px(2), margin: UiRect::top(px(8)), align_items: AlignItems::Baseline, ..default() },
            Pickable::IGNORE,
        ))
        .with_children(|r| {
            r.spawn(label(&f.title, "See also", 12.0, INK_SOFT)).insert(Pickable::IGNORE);
            for k in e.see {
                if let (Some(s), Some(pg)) = (handbook::entry(k), page_of(k)) {
                    link(r, f, s.title, pg, Some(s.key));
                }
            }
        });
    }
    catchword(p, f, book, page);
}

fn keys_page(p: &mut ChildSpawnerCommands, f: &HudFonts, book: &[Leaf], page: usize) {
    p.spawn((
        italic(f, "Most orders have a button on the unit card and the papers; these are the keys for those who prefer them.", 14.0, INK_SOFT),
        TextLayout::justify(Justify::Center),
        Node { margin: UiRect::bottom(px(6)), ..default() },
    ));
    p.spawn((
        Node { display: Display::Grid, grid_template_columns: vec![GridTrack::px(120.0), GridTrack::flex(1.0)], row_gap: px(1), column_gap: px(10), ..default() },
        Pickable::IGNORE,
    ))
    .with_children(|g| {
        for (k, what) in KEYS {
            g.spawn((label(&f.title, *k, 13.0, INK), Pickable::IGNORE));
            g.spawn(body(f, *what, 14.0, INK));
        }
    });
    catchword(p, f, book, page);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_entry_has_a_page_and_the_book_has_whole_spreads() {
        let book = leaves();
        assert_eq!(book.len() % 2, 0);
        for e in ENTRIES {
            assert!(page_of(e.key).is_some(), "{} has no page", e.key);
        }
        // Each chapter opens on a page the contents can name.
        for c in CHAPTERS {
            assert!(c.entries.first().and_then(|k| page_of(k)).is_some());
        }
    }
}
