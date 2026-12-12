//! The handbook: "Instructions for the Officer in the Field", a small
//! manual of about 1809 that the player can open over the field.
//!
//! It is bound from the same lore entries the tooltips and the staff maps
//! use (`crate::lore`), one article a page, with the numbers of this game's
//! rules set in. Chapters follow the lore's; the last is the mouse and the
//! keys. The clock stops while it is open.
//!
//! Opening it: the "Handbook" tab beside the survey map, F1, the book of
//! orders, or a right-click on anything in the HUD that has an article
//! (it opens at that page). Turning pages: click the right page to go on,
//! the left page to go back, roll the wheel, or use the thumb tabs and the
//! contents. Esc or the ribbon closes it.

use super::{
    Action, HudFonts, HudPointer, Lore,
    card::Hoverable,
    screens::Screen,
    theme::*,
};
use crate::{
    AppState, GameSet,
    input::PLAYER,
    lore::{self, Chapter, Entry},
    sim_bridge::SimRes,
};
use bevy::{
    input::mouse::AccumulatedMouseScroll,
    picking::{
        PickingSystems,
        events::PointerClick,
        hover::HoverMap,
        pointer::PointerId,
    },
    prelude::*,
};

pub fn plugin(app: &mut App) {
    app.init_resource::<Book>()
        .add_systems(OnEnter(AppState::Battle), setup)
        .add_systems(PreUpdate, open_keys.after(PickingSystems::Last).before(super::pointer).run_if(in_state(AppState::Battle)))
        .add_systems(Update, (wheel, draw, leaf).chain().in_set(GameSet::Present))
        .add_observer(on_click);
}

/// The mouse and the keys, mouse first.
pub const KEYS: &[(&str, &str)] = &[
    ("Left click", "select a unit; drag on the survey map to look there"),
    ("Shift + click", "add a unit to the selection"),
    ("Right click", "march the selection there; on the HUD, read about it here"),
    ("Order buttons", "every order is on the unit card; those that need a place ask for a click on the ground"),
    ("Staff maps", "the strip above the survey map lays supply, ground, sight, fire, holding or command over the field"),
    ("Wheel", "zoom; in this book, turn the pages"),
    ("W A S D", "move the view (Q E turn, R F tilt)"),
    ("Esc", "close what is open; else the book of orders: save, load, leave"),
    ("Space  + -", "stop the clock, faster, slower (also the buttons on the top bar)"),
    ("F1", "this book"),
    ("Shortcuts", "1 2 3 line, column, square · H halt · J attack · L hold · K charge · G guns · M by road · B works · Tab all"),
    ("Campaign", "C the map · N the army · Y the school of war (doctrine trees) · P works at a town · U I O raise · F5 quick save"),
];

/// One page of the book.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Page {
    Title,
    Contents,
    Chapter(Chapter),
    Entry(&'static Entry),
    KeysHead,
    Keys,
    Blank,
}

/// Every page, in order, always an even number (spreads of two).
fn pages() -> Vec<Page> {
    let mut p = vec![Page::Title, Page::Contents];
    for c in Chapter::ALL {
        p.push(Page::Chapter(c));
        p.extend(lore::chapter(c).map(Page::Entry));
    }
    p.push(Page::KeysHead);
    p.push(Page::Keys);
    if p.len() % 2 == 1 {
        p.push(Page::Blank);
    }
    p
}

/// The page an entry is printed on.
fn page_of(key: &str) -> Option<usize> {
    pages().iter().position(|p| matches!(p, Page::Entry(e) if e.key == key))
}

#[derive(Resource, Default)]
pub(super) struct Book {
    /// The left page of the spread shown (always even).
    spread: usize,
    /// Drawn for this spread (None: draw again).
    drawn: Option<usize>,
    /// A page turning: when it began, and which way (+1 on, -1 back).
    turning: Option<(f32, i32)>,
}

impl Book {
    /// Open at the chapter on the mouse and the keys.
    pub(super) fn at_keys(&mut self) {
        let n = pages().iter().position(|p| *p == Page::KeysHead).unwrap_or(0);
        self.spread = n / 2 * 2;
        self.drawn = None;
        self.turning = None;
    }

    /// Open at an article's page (for `--sheet handbook:<key>`).
    pub(super) fn at_entry(&mut self, key: &str) {
        if let Some(p) = page_of(key) {
            self.spread = p / 2 * 2;
            self.drawn = None;
        }
    }

    fn go(&mut self, page: usize, now: f32) {
        let spread = page / 2 * 2;
        if spread != self.spread {
            self.turning = Some((now, if spread > self.spread { 1 } else { -1 }));
            self.spread = spread;
        }
    }
}

#[derive(Component)]
struct Root;
#[derive(Component)]
struct Leaf;

#[derive(Component, Clone, Copy)]
enum Act {
    Turn(i32),
    Goto(usize),
    Close,
}

/// Seconds a page takes to turn.
const TURN_S: f32 = 0.32;
const PAGE_W: f32 = 430.0;
const PAGE_H: f32 = 580.0;
const PAPER_PAGE: Color = Color::srgb(0.955, 0.925, 0.845);
const SPINE: Color = Color::srgb(0.36, 0.22, 0.12);

fn setup(mut commands: Commands, fonts: Res<HudFonts>) {
    // The tab that opens it, to the left of the survey map.
    commands.spawn((
        paper(Node { position_type: PositionType::Absolute, bottom: px(8), right: px(268), padding: UiRect::axes(px(10), px(4)), ..default() }),
        Action::Key(KeyCode::F1),
        Hoverable,
        super::Tip("Instructions for the Officer in the Field: the arms, drill, supply, command and the keys (F1)".into()),
        Name::new("hud: handbook tab"),
        children![label(&fonts.body, "Handbook", 14.0, INK)],
    ));
}

/// F1 opens or closes the book. A right-click (or F1) on a HUD element that
/// has an article opens the book at its page.
fn open_keys(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    hover: Res<HoverMap>,
    lore_q: Query<&Lore>,
    parents: Query<&ChildOf>,
    hp: Res<HudPointer>,
    mut screen: ResMut<Screen>,
    mut book: ResMut<Book>,
) {
    let f1 = keys.just_pressed(KeyCode::F1);
    let right = mouse.just_pressed(MouseButton::Right) && hp.over_ui && hp.targeting.is_none();
    if !f1 && !right {
        return;
    }
    if *screen == Screen::Handbook {
        if f1 {
            *screen = Screen::None;
        }
        return;
    }
    // What article is under the pointer, if any.
    let key = hover.get(&PointerId::Mouse).and_then(|hits| {
        hits.keys().find_map(|&e| {
            let mut at = Some(e);
            for _ in 0..4 {
                let x = at?;
                if let Ok(l) = lore_q.get(x) {
                    return Some(l.0);
                }
                at = parents.get(x).ok().map(|p| p.parent());
            }
            None
        })
    });
    if right && key.is_none() {
        return;
    }
    if *screen != Screen::None && *screen != Screen::Handbook {
        return;
    }
    *screen = Screen::Handbook;
    book.drawn = None;
    book.turning = None;
    if let Some(p) = key.and_then(page_of) {
        book.spread = p / 2 * 2;
    }
}

fn wheel(scroll: Res<AccumulatedMouseScroll>, screen: Res<Screen>, time: Res<Time>, mut book: ResMut<Book>, mut acc: Local<f32>) {
    if *screen != Screen::Handbook {
        *acc = 0.0;
        return;
    }
    *acc += scroll.delta.y;
    if acc.abs() >= 1.0 {
        let dir = if *acc < 0.0 { 1 } else { -1 };
        *acc = 0.0;
        turn(&mut book, dir, time.elapsed_secs());
    }
}

fn turn(book: &mut Book, dir: i32, now: f32) {
    let last = pages().len() - 2;
    let to = (book.spread as i32 + dir * 2).clamp(0, last as i32) as usize;
    book.go(to, now);
}

fn on_click(mut click: On<PointerClick>, acts: Query<&Act>, mut book: ResMut<Book>, mut screen: ResMut<Screen>, time: Res<Time>) {
    let Ok(&act) = acts.get(click.entity) else { return };
    click.propagate(false);
    let now = time.elapsed_secs();
    match act {
        Act::Turn(d) => turn(&mut book, d, now),
        Act::Goto(p) => book.go(p, now),
        Act::Close => *screen = Screen::None,
    }
}

/// Build the book when it opens or its spread changes; take it away when it closes.
fn draw(
    mut commands: Commands,
    screen: Res<Screen>,
    roots: Query<Entity, With<Root>>,
    fonts: Res<HudFonts>,
    s: Res<SimRes>,
    mut book: ResMut<Book>,
) {
    if *screen != Screen::Handbook {
        for e in &roots {
            commands.entity(e).despawn();
        }
        book.drawn = None;
        return;
    }
    if book.drawn == Some(book.spread) && !roots.is_empty() {
        return;
    }
    for e in &roots {
        commands.entity(e).despawn();
    }
    book.drawn = Some(book.spread);
    let all = pages();
    let f = &*fonts;
    let spread = book.spread;
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                row_gap: px(12),
                ..default()
            },
            BackgroundColor(BACKDROP),
            GlobalZIndex(60),
            Act::Close,
            Root,
            Name::new("hud: handbook"),
        ))
        .with_children(|bg| {
            // The binding: dark leather, a little larger than the pages.
            bg.spawn((
                Node {
                    flex_direction: FlexDirection::Row,
                    padding: UiRect::all(px(10)),
                    border_radius: BorderRadius::all(px(6)),
                    ..default()
                },
                BackgroundColor(Color::srgb(0.30, 0.16, 0.09)),
                BoxShadow::new(Color::srgba(0.0, 0.0, 0.0, 0.6), px(0), px(8), px(0), px(24)),
                // A click on the binding is not a click on the backdrop.
                Act::Turn(0),
            ))
            .with_children(|b| {
                for (k, right) in [(spread, false), (spread + 1, true)] {
                    page(b, f, &s.sim, &all, k, right);
                    if !right {
                        b.spawn((Node { width: px(6), height: px(PAGE_H), ..default() }, BackgroundColor(SPINE)));
                    }
                }
                thumb_tabs(b, f, &all, spread);
                // The page that turns, laid over the book while it moves.
                b.spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        top: px(10),
                        left: px(10 + PAGE_W as i32 + 6),
                        width: px(PAGE_W),
                        height: px(PAGE_H),
                        display: Display::None,
                        ..default()
                    },
                    BackgroundColor(PAPER_PAGE),
                    Leaf,
                    Pickable::IGNORE,
                ));
            });
            bg.spawn((
                label(&f.body, "Click the right page to read on, the left to go back, or roll the wheel. Esc or a click outside closes the book.", 13.0, PAPER_HI),
                Pickable::IGNORE,
            ));
        });
}

/// The thumb tabs down the fore-edge: one per chapter.
fn thumb_tabs(b: &mut ChildSpawnerCommands, f: &HudFonts, all: &[Page], spread: usize) {
    b.spawn(Node { position_type: PositionType::Absolute, right: px(-58), top: px(24), flex_direction: FlexDirection::Column, row_gap: px(3), ..default() })
        .with_children(|t| {
            let mut tabs: Vec<(&str, usize)> = Chapter::ALL
                .iter()
                .filter_map(|c| all.iter().position(|p| *p == Page::Chapter(*c)).map(|i| (short(*c), i)))
                .collect();
            if let Some(i) = all.iter().position(|p| *p == Page::KeysHead) {
                tabs.push(("Keys", i));
            }
            let ends: Vec<usize> = tabs.iter().skip(1).map(|t| t.1).chain(std::iter::once(all.len())).collect();
            for ((name, at), end) in tabs.into_iter().zip(ends) {
                let here = (at / 2 * 2..end).contains(&spread) || (at..end).contains(&(spread + 1));
                t.spawn((
                    Node {
                        width: px(56),
                        padding: UiRect::axes(px(6), px(3)),
                        border_radius: BorderRadius::right(px(4)),
                        ..default()
                    },
                    BackgroundColor(if here { PAPER_PAGE } else { PAPER_DEEP }),
                    Act::Goto(at),
                    Hoverable,
                    children![(label(&f.title, name, 11.0, if here { INK } else { INK_SOFT }), Pickable::IGNORE)],
                ));
            }
        });
}

fn short(c: Chapter) -> &'static str {
    match c {
        Chapter::Arms => "Arms",
        Chapter::Formations => "Drill",
        Chapter::Orders => "Orders",
        Chapter::Command => "Command",
        Chapter::Fire => "Fire",
        Chapter::Campaign => "Campaign",
        Chapter::Country => "Country",
        Chapter::Overlays => "Maps",
    }
}

/// The chapter a page belongs to, for the running head.
fn chapter_of(all: &[Page], k: usize) -> Option<&'static str> {
    all[..=k.min(all.len() - 1)].iter().rev().find_map(|p| match p {
        Page::Chapter(c) => Some(c.title()),
        Page::KeysHead => Some("Of the Mouse and the Keys"),
        _ => None,
    })
}

fn roman(mut n: usize) -> String {
    let mut s = String::new();
    for (v, r) in [(10, "x"), (9, "ix"), (5, "v"), (4, "iv"), (1, "i")] {
        while n >= v {
            s.push_str(r);
            n -= v;
        }
    }
    s
}

fn page(b: &mut ChildSpawnerCommands, f: &HudFonts, sim: &rl_sim::Sim, all: &[Page], k: usize, right: bool) {
    let what = all.get(k).copied().unwrap_or(Page::Blank);
    b.spawn((
        Node {
            width: px(PAGE_W),
            height: px(PAGE_H),
            flex_direction: FlexDirection::Column,
            padding: UiRect::new(px(if right { 30 } else { 38 }), px(if right { 38 } else { 30 }), px(26), px(22)),
            overflow: Overflow::clip(),
            ..default()
        },
        BackgroundColor(PAPER_PAGE),
        // Shade toward the spine, where the paper curves into the binding.
        BoxShadow::new(Color::srgba(0.25, 0.15, 0.05, 0.35), px(if right { 6 } else { -6 }), px(0), px(-8), px(14)),
        Act::Turn(if right { 1 } else { -1 }),
    ))
    .with_children(|p| {
        // Running head.
        if !matches!(what, Page::Title | Page::Blank) {
            let head = match what {
                Page::Contents => "Contents".to_string(),
                _ => chapter_of(all, k).unwrap_or("").to_string(),
            };
            p.spawn((
                label(&f.title, head, 11.0, INK_SOFT),
                Node { align_self: if right { AlignSelf::FlexEnd } else { AlignSelf::FlexStart }, ..default() },
                Pickable::IGNORE,
            ));
            p.spawn(rule());
        }
        // The page itself.
        p.spawn(Node { flex_direction: FlexDirection::Column, flex_grow: 1.0, row_gap: px(6), ..default() }).with_children(|c| {
            body(c, f, sim, all, what);
        });
        // Folio.
        if k > 1 && !matches!(what, Page::Blank) {
            p.spawn((
                label(&f.body, (k - 1).to_string(), 12.0, INK_SOFT),
                Node { align_self: AlignSelf::Center, ..default() },
                Pickable::IGNORE,
            ));
        }
    });
}

fn text(c: &mut ChildSpawnerCommands, font: &Handle<Font>, s: impl Into<String>, size: f32, color: Color) {
    c.spawn((label(font, s, size, color), Node { max_width: px(PAGE_W - 70.0), ..default() }, Pickable::IGNORE));
}

fn centred(c: &mut ChildSpawnerCommands, font: &Handle<Font>, s: impl Into<String>, size: f32, color: Color) {
    c.spawn((
        label(font, s, size, color),
        TextLayout::justify(Justify::Center),
        Node { align_self: AlignSelf::Center, max_width: px(PAGE_W - 70.0), ..default() },
        Pickable::IGNORE,
    ));
}

fn body(c: &mut ChildSpawnerCommands, f: &HudFonts, sim: &rl_sim::Sim, all: &[Page], what: Page) {
    match what {
        Page::Blank => {}
        Page::Title => {
            c.spawn(Node { height: px(70), ..default() });
            centred(c, &f.title, "Instructions", 34.0, INK);
            centred(c, &f.body, "for the", 16.0, INK_SOFT);
            centred(c, &f.title, "Officer in the Field", 26.0, INK);
            c.spawn(rule());
            centred(
                c,
                &f.body,
                "being a short Account of the Arms, the Drill, the Supply and the Command of an Army, with Notes upon the late Wars, for the Use of young Gentlemen lately commissioned",
                15.0,
                INK,
            );
            c.spawn(rule());
            c.spawn(Node { height: px(80), ..default() });
            centred(c, &f.title, "Printed for the Staff", 13.0, INK_SOFT);
            centred(c, &f.title, "MDCCCIX", 15.0, INK);
        }
        Page::Contents => {
            centred(c, &f.title, "Contents", 24.0, INK);
            c.spawn(Node { height: px(10), ..default() });
            let mut rows: Vec<(&str, usize)> =
                Chapter::ALL.iter().filter_map(|ch| all.iter().position(|p| *p == Page::Chapter(*ch)).map(|i| (ch.title(), i))).collect();
            if let Some(i) = all.iter().position(|p| *p == Page::KeysHead) {
                rows.push(("Of the Mouse and the Keys", i));
            }
            for (n, (title, at)) in rows.into_iter().enumerate() {
                c.spawn((
                    Node { flex_direction: FlexDirection::Row, justify_content: JustifyContent::SpaceBetween, padding: UiRect::vertical(px(2)), ..default() },
                    Act::Goto(at),
                    Hoverable,
                    children![
                        (label(&f.body, format!("{}.  {title}", roman(n + 1).to_uppercase()), 16.0, INK), Pickable::IGNORE),
                        (label(&f.body, (at - 1).to_string(), 16.0, INK_SOFT), Pickable::IGNORE),
                    ],
                ));
            }
            c.spawn(Node { height: px(14), ..default() });
            text(c, &f.body, "Right-click anything on your papers that you would know more of, and this book opens at its page.", 13.0, INK_SOFT);
        }
        Page::Chapter(ch) => {
            c.spawn(Node { height: px(90), ..default() });
            let n = Chapter::ALL.iter().position(|x| *x == ch).unwrap_or(0) + 1;
            centred(c, &f.title, format!("Chapter {}", roman(n).to_uppercase()), 16.0, INK_SOFT);
            centred(c, &f.title, ch.title(), 26.0, INK);
            c.spawn(rule());
            for e in lore::chapter(ch) {
                centred(c, &f.body, e.title, 14.0, INK_SOFT);
            }
        }
        Page::Entry(e) => {
            text(c, &f.title, e.title, 24.0, INK);
            text(c, &f.body, e.tip, 15.0, INK_SOFT);
            c.spawn(rule());
            text(c, &f.title, "In the field", 13.0, INK);
            text(c, &f.body, e.game, 15.0, INK);
            if let Some(n) = lore::live(e.key, sim, PLAYER) {
                text(c, &f.body, n, 14.0, Color::srgb(0.18, 0.24, 0.42));
            }
            text(c, &f.title, "From the late wars", 13.0, INK);
            text(c, &f.body, e.period, 15.0, INK_SOFT);
        }
        Page::KeysHead => {
            c.spawn(Node { height: px(90), ..default() });
            centred(c, &f.title, "Of the Mouse", 26.0, INK);
            centred(c, &f.body, "and the", 15.0, INK_SOFT);
            centred(c, &f.title, "Keys", 26.0, INK);
            c.spawn(rule());
            centred(c, &f.body, "Every order can be given with the mouse alone. The keys are short cuts for those who want them.", 14.0, INK_SOFT);
        }
        Page::Keys => {
            for (k, what) in KEYS {
                c.spawn(Node { flex_direction: FlexDirection::Column, ..default() }).with_children(|r| {
                    r.spawn((label(&f.title, *k, 13.0, INK), Pickable::IGNORE));
                    text(r, &f.body, *what, 13.0, INK_SOFT);
                });
            }
        }
    }
}

/// The turning page: it lifts off one page, narrows to the spine, and
/// opens over the other.
fn leaf(time: Res<Time>, mut book: ResMut<Book>, mut q: Query<(&mut Node, &mut UiTransform, &mut BackgroundColor), With<Leaf>>) {
    let Ok((mut node, mut tf, mut bg)) = q.single_mut() else { return };
    let Some((t0, dir)) = book.turning else {
        if node.display != Display::None {
            node.display = Display::None;
        }
        return;
    };
    let t = (time.elapsed_secs() - t0) / TURN_S;
    if t >= 1.0 {
        book.turning = None;
        node.display = Display::None;
        return;
    }
    node.display = Display::Flex;
    // First half over the page it leaves, second half over the one it covers.
    let leaving_right = dir > 0;
    let first = t < 0.5;
    let on_right = leaving_right == first;
    let s = if first { 1.0 - t * 2.0 } else { t * 2.0 - 1.0 };
    let left = if on_right { 10.0 + PAGE_W + 6.0 } else { 10.0 };
    node.left = px(left);
    // Scale toward the spine: keep the spine edge still.
    let shift = (1.0 - s) * PAGE_W / 2.0;
    tf.scale = Vec2::new(s.max(0.001), 1.0);
    tf.translation = Val2::new(px(if on_right { -shift } else { shift }), px(0));
    // Darker as it stands up, like a leaf turned against the light.
    let shade = 0.78 + 0.22 * s;
    bg.0 = Color::srgb(0.955 * shade, 0.925 * shade, 0.845 * shade);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_entry_is_bound_and_spreads_are_whole() {
        let all = pages();
        assert_eq!(all.len() % 2, 0);
        for e in lore::ENTRIES {
            assert!(page_of(e.key).is_some(), "{} is not in the book", e.key);
        }
        assert_eq!(roman(9), "ix");
    }
}
