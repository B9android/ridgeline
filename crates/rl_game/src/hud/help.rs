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
    tooltip::HoveredLore,
    card::Hoverable,
    screens::Screen,
    theme::*,
};
use crate::{
    AppState,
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
        .add_systems(
            PreUpdate,
            open_keys.after(PickingSystems::Last).before(super::pointer).run_if(book_shown),
        )
        .add_systems(Update, (wheel, draw, leaf, rustle).chain().run_if(book_shown))
        .add_observer(on_click);
}

/// The book can be read in the field and from the main menu.
fn book_shown(state: Option<Res<State<AppState>>>) -> bool {
    state.is_some_and(|s| matches!(s.get(), AppState::Battle | AppState::Menu))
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
    /// The marbled paste-down inside the front board, with a bookplate.
    Endpaper,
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
    let mut p = vec![Page::Endpaper, Page::Title, Page::Contents];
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
    hovered: Res<HoveredLore>,
    state: Res<State<AppState>>,
    mut screen: ResMut<Screen>,
    mut book: ResMut<Book>,
) {
    let menu = *state.get() == AppState::Menu;
    // On the main menu nothing else owns Esc while the book is open.
    if menu && *screen == Screen::Handbook && keys.just_pressed(KeyCode::Escape) {
        *screen = Screen::None;
        return;
    }
    let f1 = keys.just_pressed(KeyCode::F1);
    let right = !menu && mouse.just_pressed(MouseButton::Right) && hp.over_ui && hp.targeting.is_none();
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
    // F1 over the field: the unit, town or ground the tooltip is showing.
    let key = key.or(if f1 && !menu { hovered.0 } else { None });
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
    s: Option<Res<SimRes>>,
    state: Res<State<AppState>>,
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
    // A sim left over from the last game is not this book's business on the menu.
    let sim = s.as_ref().filter(|_| *state.get() == AppState::Battle).map(|s| &s.sim);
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
                    page(b, f, sim, &all, k, right);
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

fn page(b: &mut ChildSpawnerCommands, f: &HudFonts, sim: Option<&rl_sim::Sim>, all: &[Page], k: usize, right: bool) {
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
        BackgroundColor(if what == Page::Endpaper { Color::srgb(0.47, 0.25, 0.18) } else { PAPER_PAGE }),
        // Shade toward the spine, where the paper curves into the binding.
        BoxShadow::new(Color::srgba(0.25, 0.15, 0.05, 0.35), px(if right { 6 } else { -6 }), px(0), px(-8), px(14)),
        Act::Turn(if right { 1 } else { -1 }),
    ))
    .with_children(|p| {
        // Running head.
        if !matches!(what, Page::Endpaper | Page::Title | Page::Blank) {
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
        // The foot: the folio, and the catchword (the first word of the next page).
        if k > 2 && !matches!(what, Page::Blank) {
            p.spawn(Node { flex_direction: FlexDirection::Row, justify_content: JustifyContent::SpaceBetween, ..default() }).with_children(|r| {
                r.spawn((Node { width: px(90), ..default() }, Pickable::IGNORE));
                r.spawn((label(&f.body, folio(k).to_string(), 12.0, INK_SOFT), Pickable::IGNORE));
                r.spawn((
                    label(&f.body, catchword(all.get(k + 1).copied()), 12.0, INK_SOFT),
                    TextLayout::justify(Justify::Right),
                    Node { width: px(90), ..default() },
                    Pickable::IGNORE,
                ));
            });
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

fn body(c: &mut ChildSpawnerCommands, f: &HudFonts, sim: Option<&rl_sim::Sim>, all: &[Page], what: Page) {
    match what {
        Page::Blank => {}
        Page::Endpaper => endpaper(c, f),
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
                    Node { flex_direction: FlexDirection::Row, align_items: AlignItems::FlexEnd, padding: UiRect::vertical(px(2)), ..default() },
                    Act::Goto(at),
                    Hoverable,
                ))
                .with_children(|r| {
                    r.spawn((label(&f.body, format!("{}.  {title}", roman(n + 1).to_uppercase()), 16.0, INK), Node { flex_shrink: 0.0, ..default() }, Pickable::IGNORE));
                    // Dot leaders, clipped to the gap between the title and the page.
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
                    r.spawn((label(&f.body, folio(at).to_string(), 16.0, INK_SOFT), Node { flex_shrink: 0.0, ..default() }, Pickable::IGNORE));
                });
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
            initialled(c, f, e.game);
            if let Some(n) = sim.and_then(|sim| lore::live(e.key, sim, PLAYER)) {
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

/// The printed page number: the endpaper and the title page carry none.
fn folio(k: usize) -> usize {
    k.saturating_sub(2)
}

/// The catchword at the foot of a page: the first word of the next.
fn catchword(next: Option<Page>) -> String {
    match next {
        Some(Page::Chapter(_)) | Some(Page::KeysHead) => "CHAP.".into(),
        Some(Page::Entry(e)) => e.title.split(' ').next().unwrap_or("").to_string(),
        Some(Page::Keys) => KEYS.first().map_or("", |k| k.0).split(' ').next().unwrap_or("").to_string(),
        _ => String::new(),
    }
}

/// The red of a raised initial.
const RUBRIC: Color = Color::srgb(0.62, 0.14, 0.10);

/// A paragraph that opens with a raised initial in red; the initial takes
/// any opening quote with it.
fn initialled(c: &mut ChildSpawnerCommands, f: &HudFonts, s: &str) {
    let at = s.char_indices().find(|(_, ch)| ch.is_alphanumeric()).map_or(0, |(i, ch)| i + ch.len_utf8());
    let (first, rest) = s.split_at(at);
    c.spawn((
        Text::default(),
        font(&f.body, 15.0),
        TextColor(INK),
        Node { max_width: px(PAGE_W - 70.0), ..default() },
        Pickable::IGNORE,
    ))
    .with_children(|t| {
        t.spawn((TextSpan::new(first), font(&f.title, 26.0), TextColor(RUBRIC)));
        t.spawn((TextSpan::new(rest), font(&f.body, 15.0), TextColor(INK)));
    });
}

/// The marbled paste-down inside the front board, and the bookplate on it.
fn endpaper(c: &mut ChildSpawnerCommands, f: &HudFonts) {
    let blot = |x: f32, y: f32, col: Color| {
        Gradient::Radial(RadialGradient::new(
            UiPosition::new(Vec2::new(-0.5 + x, -0.5 + y), px(0), px(0)),
            RadialGradientShape::FarthestCorner,
            vec![ColorStop::new(col, percent(0)), ColorStop::new(col.with_alpha(0.0), percent(38))],
        ))
    };
    c.spawn((
        Node { position_type: PositionType::Absolute, left: px(-38), right: px(-30), top: px(-26), bottom: px(-22), ..default() },
        BackgroundGradient(vec![
            blot(0.2, 0.15, Color::srgba(0.20, 0.27, 0.45, 0.55)),
            blot(0.8, 0.35, Color::srgba(0.75, 0.55, 0.25, 0.45)),
            blot(0.35, 0.6, Color::srgba(0.55, 0.12, 0.10, 0.55)),
            blot(0.75, 0.85, Color::srgba(0.20, 0.27, 0.45, 0.5)),
            blot(0.1, 0.9, Color::srgba(0.75, 0.55, 0.25, 0.4)),
        ]),
        Pickable::IGNORE,
    ));
    c.spawn((Node { flex_grow: 1.0, ..default() }, Pickable::IGNORE));
    c.spawn((
        Node {
            align_self: AlignSelf::Center,
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            padding: UiRect::axes(px(26), px(16)),
            border: UiRect::all(px(3)),
            row_gap: px(4),
            ..default()
        },
        BackgroundColor(PAPER_PAGE),
        BorderColor::all(INK_SOFT),
        BoxShadow::new(Color::srgba(0.0, 0.0, 0.0, 0.3), px(1), px(2), px(0), px(4)),
        Pickable::IGNORE,
    ))
    .with_children(|b| {
        b.spawn((label(&f.title, "Ex Libris", 20.0, INK), Pickable::IGNORE));
        b.spawn((label(&f.body, "an officer of the line,", 14.0, INK_SOFT), Pickable::IGNORE));
        b.spawn((label(&f.body, "newly come to the army", 14.0, INK_SOFT), Pickable::IGNORE));
    });
    c.spawn((Node { flex_grow: 1.2, ..default() }, Pickable::IGNORE));
}

/// A rustle of paper each time a leaf starts to turn.
fn rustle(
    mut commands: Commands,
    book: Res<Book>,
    sounds: Option<Res<crate::sound::Sounds>>,
    state: Option<Res<crate::sound::SoundState>>,
    mut last: Local<Option<f32>>,
) {
    let Some((t0, _)) = book.turning else { return };
    if *last == Some(t0) {
        return;
    }
    *last = Some(t0);
    if state.is_some_and(|s| s.muted) {
        return;
    }
    if let Some(sounds) = sounds {
        commands.spawn((AudioPlayer(sounds.page.clone()), PlaybackSettings::DESPAWN.with_volume(bevy::audio::Volume::Linear(0.8))));
    }
}
