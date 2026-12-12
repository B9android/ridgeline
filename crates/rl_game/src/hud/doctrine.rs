//! Two sheets laid over the field:
//! - School of War (Y): the doctrine and technology trees, one tab per tree,
//!   each laid out as a research tree: a card per doctrine, with lines from
//!   what it needs down to what it opens. Doctrines come from any tree, in
//!   any order the prerequisites allow; there is no fixed build. Hold the
//!   right mouse button and drag to pan a tree; left-click a card for a note
//!   on what it does, and on campaign adopt it from there. Keys 1-8 switch
//!   trees. In a single battle the doctrines are fixed and the sheet only
//!   shows them.
//! - Works (P): a town's buildings and the regiments it can raise.

use super::{HudFonts, card::Hoverable, set_text, show, theme::*};
use crate::{
    AppState, GameSet, Launch,
    command_ui::Menu,
    input::PLAYER,
    sim_bridge::{Order, SimRes},
};
use bevy::{
    picking::{events::PointerClick, pointer::PointerButton},
    prelude::*,
};
use rl_rules::{Branch, DOCTRINES, Doctrine, Effect, doctrine};
use rl_sim::{Arm, Command, Sim, campaign::Building};

pub fn plugin(app: &mut App) {
    app.insert_resource(TreeView::new())
        .add_systems(OnEnter(AppState::Battle), (setup, open_at_launch).chain())
        .add_systems(Update, (tree_input, doctrine_sheet, works_sheet).chain().in_set(GameSet::Present))
        .add_observer(on_click);
}

/// The trees, one tab each: the branch, its tab name and a line on it.
pub const TREES: [(Branch, &str, &str); 8] = [
    (Branch::InfantryDrill, "Drill", "How the foot march, form, fire and charge."),
    (Branch::LightTroops, "Light Troops", "Skirmish screens, open order and rifles."),
    (Branch::Cavalry, "Cavalry", "The weight of the charge and the rally after it."),
    (Branch::Artillery, "Artillery", "Gun crews, canister, horse guns and emplacements."),
    (Branch::Staff, "Staff", "How fast orders are made and carried."),
    (Branch::Logistics, "Supply", "Bread, depots, forage and wagons."),
    (Branch::Engineering, "Engineers", "Digging, and the works that can be dug."),
    (Branch::Weapons, "Arms", "Locks, cartridges and powder."),
];

// Tree geometry, in logical pixels.
const CARD_W: f32 = 236.0;
const CARD_H: f32 = 104.0;
const COL_W: f32 = 276.0;
const ROW_H: f32 = 164.0;
const PAD: f32 = 36.0;
const LINK: f32 = 3.0;
const POP_W: f32 = 330.0;
/// How far a tree can be dragged past its edges.
const SLACK: f32 = 160.0;

/// One tree laid out: each doctrine's place as (index into `DOCTRINES`,
/// column centre in card columns, row), and the tree's size in columns and
/// rows. Children sit under the doctrine they need, roots side by side, so
/// the tree reads top to bottom like a research tree.
#[derive(Clone, Debug, PartialEq)]
pub struct TreeLayout {
    pub nodes: Vec<(usize, f32, usize)>,
    pub cols: f32,
    pub rows: usize,
}

/// The doctrine of the same tree that `ix` hangs from (its first such
/// prerequisite), if any.
fn tree_parent(ix: usize) -> Option<usize> {
    let d = &DOCTRINES[ix];
    d.requires.iter().filter_map(|r| DOCTRINES.iter().position(|x| x.id == *r)).find(|&p| DOCTRINES[p].branch == d.branch)
}

pub fn layout(branch: Branch) -> TreeLayout {
    let ids: Vec<usize> = (0..DOCTRINES.len()).filter(|&i| DOCTRINES[i].branch == branch).collect();
    fn kids(ids: &[usize], p: Option<usize>) -> Vec<usize> {
        ids.iter().copied().filter(|&i| tree_parent(i) == p).collect()
    }
    fn span(ids: &[usize], n: usize) -> f32 {
        let k = kids(ids, Some(n));
        if k.is_empty() { 1.0 } else { k.iter().map(|&c| span(ids, c)).sum() }
    }
    fn place(ids: &[usize], n: usize, left: f32, row: usize, out: &mut Vec<(usize, f32, usize)>) {
        out.push((n, left + span(ids, n) / 2.0, row));
        let mut x = left;
        for c in kids(ids, Some(n)) {
            place(ids, c, x, row + 1, out);
            x += span(ids, c);
        }
    }
    let mut roots = kids(&ids, None);
    // The deepest families first, so the big trunk sits at the left.
    roots.sort_by(|&a, &b| span(&ids, b).total_cmp(&span(&ids, a)));
    let mut nodes = Vec::new();
    let mut x = 0.0;
    for r in roots {
        place(&ids, r, x, 0, &mut nodes);
        x += span(&ids, r);
    }
    let rows = nodes.iter().map(|n| n.2 + 1).max().unwrap_or(0);
    TreeLayout { nodes, cols: x, rows }
}

/// Top-left corner of a card at (column centre, row), in canvas pixels.
fn card_at(col: f32, row: usize) -> Vec2 {
    Vec2::new(PAD + col * COL_W - CARD_W / 2.0, PAD + row as f32 * ROW_H)
}

fn canvas_size(l: &TreeLayout) -> Vec2 {
    Vec2::new(PAD * 2.0 + l.cols * COL_W - (COL_W - CARD_W), PAD * 2.0 + l.rows as f32 * ROW_H - (ROW_H - CARD_H))
}

/// Which tree is open, where each is panned to, and which card's note is up.
#[derive(Resource)]
pub struct TreeView {
    pub tab: usize,
    pan: [Vec2; 8],
    fitted: [bool; 8],
    /// Cursor position last frame while the right button is held.
    drag: Option<Vec2>,
    /// The card whose note is open.
    pub open: Option<usize>,
    /// Each doctrine's tree and its card's top-left in canvas pixels.
    place: Vec<(usize, Vec2)>,
    size: [Vec2; 8],
}

impl TreeView {
    fn new() -> TreeView {
        let mut place = vec![(0, Vec2::ZERO); DOCTRINES.len()];
        let mut size = [Vec2::ZERO; 8];
        for (t, (branch, ..)) in TREES.iter().enumerate() {
            let l = layout(*branch);
            for &(ix, col, row) in &l.nodes {
                place[ix] = (t, card_at(col, row));
            }
            size[t] = canvas_size(&l);
        }
        TreeView { tab: 0, pan: [Vec2::ZERO; 8], fitted: [false; 8], drag: None, open: None, place, size }
    }

    /// Open a doctrine's tree with its note up.
    pub fn show_doctrine(&mut self, ix: usize) {
        self.tab = self.place[ix].0;
        self.open = Some(ix);
    }

    /// Keep a tree from being dragged out of sight.
    fn clamp(&self, tab: usize, pan: Vec2, view: Vec2) -> Vec2 {
        let room = view - self.size[tab];
        let lo = room.min(Vec2::ZERO) - SLACK;
        let hi = room.max(Vec2::ZERO) + SLACK;
        pan.clamp(lo, hi)
    }
}

#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum Sheet {
    Doctrine,
    Works,
}

#[derive(Component)]
struct DocCard(usize);

#[derive(Component)]
struct DocState(usize);

#[derive(Component)]
struct TreeTab(usize);

#[derive(Component)]
struct TabLabel(usize);

#[derive(Component)]
struct Viewport;

#[derive(Component)]
struct Canvas(usize);

/// One segment of the line from a prerequisite to what it opens.
#[derive(Component)]
struct Link {
    from: usize,
    to: usize,
}

#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum DocPart {
    Points,
    TreeNote,
    Enemy,
}

#[derive(Component)]
struct Popup;

#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum PopPart {
    Title,
    Meta,
    Needs,
    Blurb,
    Effects,
    Leads,
    State,
    Button,
}

#[derive(Component)]
struct PopAdopt;

#[derive(Component)]
struct PopClose;

#[derive(Component)]
struct Close;

#[derive(Component, Clone, Copy)]
enum WorkCard {
    Build(usize),
    Raise(Arm),
}

#[derive(Component)]
struct WorkState(usize);

#[derive(Component)]
struct WorksTitle;

/// M11: what a doctrine does to the physical numbers of an untrained army,
/// one line per effect ("Form square: 45 s -> 30 s").
fn physical_lines(d: &Doctrine) -> Vec<String> {
    let lines: Vec<String> = rl_rules::Rules::baseline().effect_lines(d).into_iter().map(|l| l.replace("->", "\u{2192}")).collect();
    if !lines.is_empty() {
        return lines;
    }
    d.effects
        .iter()
        .map(|e| match *e {
            Effect::Unlock(rl_rules::Unlock::Work(w)) => format!("Unlocks the {}", w.name()),
            e => format!("{e:?}"),
        })
        .collect()
}

/// Where a doctrine stands for the player's army.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NodeState {
    Adopted,
    /// On campaign, open and affordable.
    Ready,
    /// On campaign, open but more points than the purse holds.
    Dear,
    /// Waits on a prerequisite.
    Locked,
    /// A single battle: not taken, and cannot be now.
    Fixed,
}

fn node_state(sim: &Sim, ix: usize) -> NodeState {
    let d = &DOCTRINES[ix];
    let l = &sim.armies[PLAYER.idx()].loadout;
    if l.picked.contains(&d.id) {
        return NodeState::Adopted;
    }
    let Some(c) = &sim.campaign else {
        return NodeState::Fixed;
    };
    if !d.requires.iter().all(|r| l.picked.contains(r)) || !d.implemented() {
        return NodeState::Locked;
    }
    if c.purse[PLAYER.idx()].points >= d.cost { NodeState::Ready } else { NodeState::Dear }
}

fn missing(sim: &Sim, d: &Doctrine) -> Vec<&'static str> {
    let l = &sim.armies[PLAYER.idx()].loadout;
    d.requires.iter().filter(|r| !l.picked.contains(r)).filter_map(|r| doctrine(r)).map(|p| p.name).collect()
}

fn backdrop(commands: &mut Commands, sheet: Sheet) -> Entity {
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                display: Display::None,
                ..default()
            },
            BackgroundColor(BACKDROP),
            GlobalZIndex(50),
            sheet,
            Name::new("hud: sheet"),
        ))
        .id()
}

fn close_button(p: &mut ChildSpawnerCommands, f: &HudFonts) {
    p.spawn((
        Node { padding: UiRect::axes(px(12), px(3)), border: UiRect::all(px(1)), border_radius: BorderRadius::all(px(3)), ..default() },
        BackgroundColor(PAPER_HI),
        BorderColor::all(RULE),
        Close,
        Hoverable,
        children![label(&f.body, "Close (Esc)", 14.0, INK)],
    ));
}

/// The three segments of an elbow line from the bottom of card `a` to the
/// top of card `b` (canvas pixels): down, across, down.
fn elbow(a: Vec2, b: Vec2) -> [Rect; 3] {
    let x0 = a.x + CARD_W / 2.0;
    let x1 = b.x + CARD_W / 2.0;
    let y0 = a.y + CARD_H;
    let y1 = b.y;
    let mid = (y0 + y1) / 2.0;
    let h = LINK / 2.0;
    [Rect::new(x0 - h, y0, x0 + h, mid + h), Rect::new(x0.min(x1) - h, mid - h, x0.max(x1) + h, mid + h), Rect::new(x1 - h, mid - h, x1 + h, y1)]
}

fn setup(mut commands: Commands, fonts: Res<HudFonts>, view: Res<TreeView>) {
    let f = &*fonts;
    // School of War.
    let root = backdrop(&mut commands, Sheet::Doctrine);
    commands.entity(root).with_children(|b| {
        b.spawn(paper(Node {
            width: percent(94),
            max_width: px(1280),
            height: percent(90),
            max_height: px(840),
            flex_direction: FlexDirection::Column,
            padding: UiRect::all(px(16)),
            ..default()
        }))
        .insert(BackgroundColor(PAPER.with_alpha(0.985)))
        .with_children(|sheet| {
            sheet
                .spawn(Node { flex_direction: FlexDirection::Row, justify_content: JustifyContent::SpaceBetween, align_items: AlignItems::Center, ..default() })
                .with_children(|h| {
                    h.spawn(Node { flex_direction: FlexDirection::Column, ..default() }).with_children(|t| {
                        t.spawn(label(&f.title, "School of War", 32.0, INK));
                        t.spawn((label(&f.body, "", 15.0, INK_SOFT), DocPart::Points));
                    });
                    close_button(h, f);
                });
            // One tab per tree.
            sheet.spawn(Node { flex_direction: FlexDirection::Row, column_gap: px(4), margin: UiRect::top(px(10)), ..default() }).with_children(|tabs| {
                for (t, (_, name, _)) in TREES.iter().enumerate() {
                    tabs.spawn((
                        TreeTab(t),
                        Hoverable,
                        Node {
                            flex_direction: FlexDirection::Column,
                            align_items: AlignItems::Center,
                            padding: UiRect::axes(px(12), px(5)),
                            border: UiRect { left: px(1), right: px(1), top: px(1), bottom: px(0) },
                            border_radius: BorderRadius::top(px(4)),
                            ..default()
                        },
                        BackgroundColor(PAPER_DEEP),
                        BorderColor::all(RULE),
                    ))
                    .with_children(|tab| {
                        tab.spawn((Text::new(*name), bold(&f.body, 15.0), TextColor(INK)));
                        tab.spawn((label(&f.body, "", 11.0, INK_SOFT), TabLabel(t)));
                    });
                }
            });
            // The tree itself: a clipped window onto a larger canvas.
            sheet
                .spawn((
                    Viewport,
                    Node { flex_grow: 1.0, min_height: px(0), border: UiRect::all(px(1)), overflow: Overflow::clip(), ..default() },
                    BackgroundColor(PAPER_DEEP.with_alpha(0.55)),
                    BorderColor::all(RULE),
                ))
                .with_children(|vp| {
                    for (t, (branch, ..)) in TREES.iter().enumerate() {
                        let l = layout(*branch);
                        let size = view.size[t];
                        vp.spawn((
                            Canvas(t),
                            Node { position_type: PositionType::Absolute, width: px(size.x), height: px(size.y), display: Display::None, ..default() },
                        ))
                        .with_children(|cv| {
                            // Lines first, so cards draw over them.
                            for &(ix, ..) in &l.nodes {
                                for r in DOCTRINES[ix].requires {
                                    let Some(p) = DOCTRINES.iter().position(|x| x.id == *r) else { continue };
                                    if view.place[p].0 != t {
                                        continue;
                                    }
                                    for seg in elbow(view.place[p].1, view.place[ix].1) {
                                        cv.spawn((
                                            Link { from: p, to: ix },
                                            Node {
                                                position_type: PositionType::Absolute,
                                                left: px(seg.min.x),
                                                top: px(seg.min.y),
                                                width: px(seg.width()),
                                                height: px(seg.height()),
                                                ..default()
                                            },
                                            BackgroundColor(RULE.with_alpha(0.45)),
                                            Pickable::IGNORE,
                                        ));
                                    }
                                }
                            }
                            for &(ix, ..) in &l.nodes {
                                let d = &DOCTRINES[ix];
                                let at = view.place[ix].1;
                                cv.spawn((
                                    DocCard(ix),
                                    Hoverable,
                                    super::Lore("doctrine"),
                                    Node {
                                        position_type: PositionType::Absolute,
                                        left: px(at.x),
                                        top: px(at.y),
                                        width: px(CARD_W),
                                        height: px(CARD_H),
                                        flex_direction: FlexDirection::Column,
                                        padding: UiRect::all(px(8)),
                                        border: UiRect::all(px(2)),
                                        border_radius: BorderRadius::all(px(4)),
                                        overflow: Overflow::clip(),
                                        ..default()
                                    },
                                    BackgroundColor(PAPER_HI),
                                    BorderColor::all(RULE),
                                ))
                                .with_children(|c| {
                                    c.spawn(Node { flex_direction: FlexDirection::Row, justify_content: JustifyContent::SpaceBetween, ..default() })
                                        .insert(Pickable::IGNORE)
                                        .with_children(|r| {
                                            r.spawn((Text::new(d.name), bold(&f.body, 15.0), TextColor(INK), Pickable::IGNORE));
                                            r.spawn((label(&f.title, format!("{} pt", d.cost), 13.0, INK_SOFT), Pickable::IGNORE));
                                        });
                                    for line in physical_lines(d).into_iter().take(2) {
                                        c.spawn((label(&f.body, line, 11.0, INK), Pickable::IGNORE));
                                    }
                                    c.spawn(Node { flex_grow: 1.0, ..default() }).insert(Pickable::IGNORE);
                                    c.spawn((label(&f.title, "", 12.0, INK_SOFT), DocState(ix), Pickable::IGNORE));
                                });
                            }
                        });
                    }
                    // The note on the clicked card.
                    vp.spawn((
                        Popup,
                        paper(Node {
                            position_type: PositionType::Absolute,
                            width: px(POP_W),
                            flex_direction: FlexDirection::Column,
                            row_gap: px(4),
                            padding: UiRect::all(px(12)),
                            border: UiRect::all(px(1)),
                            border_radius: BorderRadius::all(px(4)),
                            display: Display::None,
                            ..default()
                        }),
                    ))
                    .insert(BackgroundColor(PAPER_HI))
                    .with_children(|p| {
                        p.spawn(Node { flex_direction: FlexDirection::Row, justify_content: JustifyContent::SpaceBetween, ..default() }).with_children(|r| {
                            r.spawn((Text::new(""), bold(&f.title, 20.0), TextColor(INK), PopPart::Title));
                            r.spawn((
                                PopClose,
                                Hoverable,
                                Node { padding: UiRect::axes(px(7), px(0)), border_radius: BorderRadius::all(px(3)), ..default() },
                                children![label(&f.body, "\u{00d7}", 18.0, INK_SOFT)],
                            ));
                        });
                        p.spawn((label(&f.body, "", 12.0, INK_SOFT), PopPart::Meta));
                        p.spawn((label(&f.body, "", 13.0, INK), PopPart::Blurb));
                        p.spawn(rule());
                        p.spawn((label(&f.body, "", 13.0, INK), PopPart::Effects));
                        p.spawn(rule());
                        p.spawn((label(&f.body, "", 12.0, INK_SOFT), PopPart::Needs));
                        p.spawn((label(&f.body, "", 12.0, INK_SOFT), PopPart::Leads));
                        p.spawn((label(&f.title, "", 13.0, INK_SOFT), PopPart::State));
                        p.spawn((
                            PopAdopt,
                            Hoverable,
                            Node {
                                justify_content: JustifyContent::Center,
                                padding: UiRect::axes(px(10), px(5)),
                                margin: UiRect::top(px(4)),
                                border: UiRect::all(px(1)),
                                border_radius: BorderRadius::all(px(3)),
                                ..default()
                            },
                            BackgroundColor(PAPER),
                            BorderColor::all(RULE),
                        ))
                        .with_children(|b| {
                            b.spawn((label(&f.title, "", 15.0, INK), PopPart::Button));
                        });
                    });
                });
            sheet
                .spawn(Node { flex_direction: FlexDirection::Row, justify_content: JustifyContent::SpaceBetween, margin: UiRect::top(px(6)), ..default() })
                .with_children(|r| {
                    r.spawn((label(&f.body, "", 13.0, INK_SOFT), DocPart::TreeNote));
                    r.spawn(label(&f.body, "Hold the right mouse button to pan · click a card for its note · 1-8 change tree", 13.0, INK_SOFT));
                });
            sheet.spawn((label(&f.body, "", 13.0, INK_SOFT), DocPart::Enemy, Node { margin: UiRect::top(px(2)), ..default() }));
        });
    });
    // Works at a town.
    let root = backdrop(&mut commands, Sheet::Works);
    commands.entity(root).with_children(|b| {
        b.spawn(paper(Node { width: px(720), flex_direction: FlexDirection::Column, padding: UiRect::all(px(16)), ..default() }))
            .insert(BackgroundColor(PAPER.with_alpha(0.985)))
            .with_children(|sheet| {
                sheet
                    .spawn(Node {
                        flex_direction: FlexDirection::Row,
                        justify_content: JustifyContent::SpaceBetween,
                        align_items: AlignItems::Center,
                        ..default()
                    })
                    .with_children(|h| {
                        h.spawn((label(&f.title, "", 28.0, INK), WorksTitle));
                        close_button(h, f);
                    });
                sheet.spawn(rule());
                let card = |row: &mut ChildSpawnerCommands, tag: WorkCard, name: &str, what: &str, k: usize| {
                    row.spawn((
                        tag,
                        Hoverable,
                        Node {
                            flex_direction: FlexDirection::Column,
                            flex_grow: 1.0,
                            flex_basis: px(0),
                            padding: UiRect::all(px(8)),
                            border: UiRect::all(px(1)),
                            border_radius: BorderRadius::all(px(3)),
                            ..default()
                        },
                        BackgroundColor(PAPER_HI),
                        BorderColor::all(RULE),
                    ))
                    .with_children(|c| {
                        c.spawn((Text::new(name), bold(&f.body, 17.0), TextColor(INK)));
                        c.spawn(label(&f.body, what, 13.0, INK));
                        c.spawn((label(&f.title, "", 12.0, INK_SOFT), WorkState(k), Node { margin: UiRect::top(px(4)), ..default() }));
                    });
                };
                sheet.spawn(label(&f.title, "Buildings", 17.0, INK));
                sheet.spawn(Node { flex_direction: FlexDirection::Row, column_gap: px(8), margin: UiRect::vertical(px(4)), ..default() }).with_children(
                    |row| {
                        for (i, b) in Building::ALL.iter().enumerate() {
                            let what = match b {
                                Building::Depot => "Feeds the army out to its supply range.",
                                Building::Barracks => "Doubles the recruits and raises regiments.",
                                Building::Academy => "Doctrine points come faster.",
                            };
                            card(row, WorkCard::Build(i), b.name(), what, i);
                        }
                    },
                );
                sheet.spawn(label(&f.title, "Raise a Regiment", 17.0, INK));
                sheet.spawn(Node { flex_direction: FlexDirection::Row, column_gap: px(8), margin: UiRect::vertical(px(4)), ..default() }).with_children(
                    |row| {
                        for (k, arm, what) in [
                            (3, Arm::Infantry, "A battalion of raw foot, who will want drill."),
                            (4, Arm::Cavalry, "A regiment of light horse."),
                            (5, Arm::Artillery, "A battery of field guns."),
                        ] {
                            card(row, WorkCard::Raise(arm), arm_name(arm), what, k);
                        }
                    },
                );
            });
    });
}

/// `--sheet doctrine` opens the School of War at the start (screenshots);
/// `--sheet doctrine:<id>` opens that doctrine's tree with its note up.
fn open_at_launch(launch: Res<Launch>, mut menu: ResMut<Menu>, mut view: ResMut<TreeView>) {
    let Some(sheet) = launch.sheet.as_deref() else {
        return;
    };
    let Some(rest) = sheet.strip_prefix("doctrine") else {
        return;
    };
    *menu = Menu::Doctrine;
    if let Some(ix) = rest.strip_prefix(':').and_then(|id| DOCTRINES.iter().position(|d| d.id == id)) {
        view.show_doctrine(ix);
    }
}

/// Keys 1-8 change tree; the right button held pans it.
fn tree_input(
    menu: Res<Menu>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window>,
    viewports: Query<&ComputedNode, With<Viewport>>,
    mut view: ResMut<TreeView>,
) {
    if *menu != Menu::Doctrine {
        view.drag = None;
        return;
    }
    let digits = [KeyCode::Digit1, KeyCode::Digit2, KeyCode::Digit3, KeyCode::Digit4, KeyCode::Digit5, KeyCode::Digit6, KeyCode::Digit7, KeyCode::Digit8];
    if let Some(t) = digits.iter().position(|&k| keys.just_pressed(k))
        && t != view.tab
    {
        view.tab = t;
        view.open = None;
    }
    let Ok(vp) = viewports.single() else { return };
    let size = vp.size() * vp.inverse_scale_factor();
    if size.x <= 0.0 {
        return;
    }
    let t = view.tab;
    if !view.fitted[t] {
        // Centre a tree that fits; otherwise start at its left edge.
        let room = size - view.size[t];
        view.pan[t] = Vec2::new(if room.x > 0.0 { room.x / 2.0 } else { 0.0 }, if room.y > 0.0 { room.y / 3.0 } else { 0.0 });
        view.fitted[t] = true;
    }
    let cursor = windows.single().ok().and_then(|w| w.cursor_position());
    if mouse.pressed(MouseButton::Right) {
        if let (Some(last), Some(now)) = (view.drag, cursor) {
            let pan = view.pan[t] + (now - last);
            view.pan[t] = view.clamp(t, pan, size);
        }
        view.drag = cursor;
    } else {
        view.drag = None;
        let pan = view.pan[t];
        view.pan[t] = view.clamp(t, pan, size);
    }
}

fn doctrine_sheet(
    menu: Res<Menu>,
    s: Res<SimRes>,
    view: Res<TreeView>,
    viewports: Query<&ComputedNode, With<Viewport>>,
    mut sheets: Query<(&Sheet, &mut Node), (Without<Canvas>, Without<Popup>, Without<PopAdopt>)>,
    mut canvases: Query<(&Canvas, &mut Node), (Without<Sheet>, Without<Popup>, Without<PopAdopt>)>,
    mut popup: Query<&mut Node, (With<Popup>, Without<Sheet>, Without<Canvas>, Without<PopAdopt>)>,
    mut adopt: Query<(&mut Node, &mut BackgroundColor, &mut BorderColor), (With<PopAdopt>, Without<Sheet>, Without<Canvas>, Without<Popup>)>,
    mut cards: Query<(&DocCard, &mut BackgroundColor, &mut BorderColor), (Without<TreeTab>, Without<Link>, Without<PopAdopt>)>,
    mut tabs: Query<(&TreeTab, &mut BackgroundColor, &mut BorderColor), (Without<DocCard>, Without<Link>, Without<PopAdopt>)>,
    mut links: Query<(&Link, &mut BackgroundColor), (Without<DocCard>, Without<TreeTab>, Without<PopAdopt>)>,
    mut texts: Query<(&mut Text, &mut TextColor, Option<&DocState>, Option<&TabLabel>, Option<&DocPart>, Option<&PopPart>)>,
) {
    let open = *menu == Menu::Doctrine;
    for (sheet, mut node) in &mut sheets {
        if *sheet == Sheet::Doctrine {
            show(&mut node, open);
        }
    }
    if !open {
        return;
    }
    let sim = &s.sim;
    let t = view.tab;
    let pan = view.pan[t];
    for (c, mut node) in &mut canvases {
        show(&mut node, c.0 == t);
        if c.0 == t && (node.left != px(pan.x) || node.top != px(pan.y)) {
            node.left = px(pan.x);
            node.top = px(pan.y);
        }
    }
    let state = |ix: usize| node_state(sim, ix);
    for (card, mut bg, mut border) in &mut cards {
        let st = state(card.0);
        let (b, mut r) = match st {
            NodeState::Adopted => (GILT.with_alpha(0.32), GILT),
            NodeState::Ready => (PAPER_HI, INK),
            NodeState::Dear => (PAPER_HI, RULE),
            NodeState::Locked | NodeState::Fixed => (PAPER_DEEP.with_alpha(0.6), RULE.with_alpha(0.35)),
        };
        if view.open == Some(card.0) {
            r = FRENCH;
        }
        if bg.0 != b {
            bg.0 = b;
        }
        if *border != BorderColor::all(r) {
            *border = BorderColor::all(r);
        }
    }
    for (link, mut bg) in &mut links {
        let c = match (state(link.from), state(link.to)) {
            (NodeState::Adopted, NodeState::Adopted) => GILT,
            (NodeState::Adopted, _) => GILT.with_alpha(0.6),
            _ => RULE.with_alpha(0.4),
        };
        if bg.0 != c {
            bg.0 = c;
        }
    }
    for (tab, mut bg, mut border) in &mut tabs {
        let (b, r) = if tab.0 == t { (PAPER_HI, INK) } else { (PAPER_DEEP, RULE.with_alpha(0.6)) };
        if bg.0 != b {
            bg.0 = b;
        }
        if *border != BorderColor::all(r) {
            *border = BorderColor::all(r);
        }
    }

    // The note on the open card.
    let size = viewports.single().map(|vp| vp.size() * vp.inverse_scale_factor()).unwrap_or(Vec2::new(1200.0, 600.0));
    let note = view.open.filter(|&ix| view.place[ix].0 == t);
    if let Ok(mut node) = popup.single_mut() {
        show(&mut node, note.is_some());
        if let Some(ix) = note {
            let at = view.place[ix].1 + pan;
            let mut x = at.x + CARD_W + 12.0;
            if x + POP_W > size.x - 6.0 {
                x = at.x - POP_W - 12.0;
            }
            let x = x.clamp(6.0, (size.x - POP_W - 6.0).max(6.0));
            let y = at.y.clamp(6.0, (size.y - 330.0).max(6.0));
            if node.left != px(x) || node.top != px(y) {
                node.left = px(x);
                node.top = px(y);
            }
        }
    }
    let note_state = note.map(state);
    if let Ok((mut node, mut bg, mut border)) = adopt.single_mut() {
        show(&mut node, sim.campaign.is_some() && note_state.is_some_and(|st| st != NodeState::Adopted));
        let (b, r) = if note_state == Some(NodeState::Ready) { (GILT.with_alpha(0.35), INK) } else { (PAPER, RULE.with_alpha(0.5)) };
        if bg.0 != b {
            bg.0 = b;
        }
        if *border != BorderColor::all(r) {
            *border = BorderColor::all(r);
        }
    }

    let points = sim.campaign.as_ref().map(|c| c.purse[PLAYER.idx()]);
    let picked = &sim.armies[PLAYER.idx()].loadout.picked;
    for (mut text, mut color, ds, tl, dp, pp) in &mut texts {
        let (v, c): (String, Option<Color>) = if let Some(ds) = ds {
            let d = &DOCTRINES[ds.0];
            match state(ds.0) {
                NodeState::Adopted => ("Adopted".into(), Some(INK)),
                NodeState::Ready => ("Ready to adopt".into(), Some(GOOD)),
                NodeState::Dear => (format!("Needs {} points", d.cost), Some(WARN)),
                NodeState::Locked => (format!("After {}", missing(sim, d).join(", ")), Some(INK_FAINT)),
                NodeState::Fixed => ("Not taken".into(), Some(INK_FAINT)),
            }
        } else if let Some(tl) = tl {
            let branch = TREES[tl.0].0;
            let all = DOCTRINES.iter().filter(|d| d.branch == branch).count();
            let have = DOCTRINES.iter().filter(|d| d.branch == branch && picked.contains(&d.id)).count();
            let ready = DOCTRINES.iter().enumerate().filter(|(i, d)| d.branch == branch && state(*i) == NodeState::Ready).count();
            let v = if ready > 0 { format!("{have}/{all} · {ready} ready") } else { format!("{have}/{all} adopted") };
            (v, Some(if ready > 0 { GOOD } else { INK_SOFT }))
        } else if let Some(dp) = dp {
            let v = match dp {
                DocPart::Points => match points {
                    Some(p) => format!(
                        "{} doctrine points to spend, {}/10 toward the next. Take doctrines from any tree, in any order their prerequisites allow.",
                        p.points, p.merit
                    ),
                    None => "In a single battle each army's doctrines are fixed. Choose them on campaign.".into(),
                },
                DocPart::TreeNote => format!("{}: {}", TREES[t].1, TREES[t].2),
                DocPart::Enemy => {
                    let theirs: Vec<&str> = sim.armies[PLAYER.foe().idx()].loadout.picked.iter().filter_map(|id| doctrine(id)).map(|d| d.name).collect();
                    format!("The enemy is known to practise: {}", if theirs.is_empty() { "nothing out of the ordinary".into() } else { theirs.join(", ") })
                }
            };
            (v, None)
        } else if let (Some(pp), Some(ix)) = (pp, note) {
            let d = &DOCTRINES[ix];
            let st = state(ix);
            match pp {
                PopPart::Title => (d.name.into(), None),
                PopPart::Meta => (format!("{} tree · {} doctrine point{}", TREES[t].1, d.cost, if d.cost == 1 { "" } else { "s" }), None),
                PopPart::Blurb => (d.blurb.into(), None),
                PopPart::Effects => (physical_lines(d).join("\n"), None),
                PopPart::Needs => {
                    let need: Vec<&str> = d.requires.iter().filter_map(|r| doctrine(r)).map(|p| p.name).collect();
                    if need.is_empty() {
                        ("Needs nothing first.".into(), Some(INK_SOFT))
                    } else {
                        let met = d.requires.iter().all(|r| picked.contains(r));
                        (format!("Needs {}.", need.join(" and ")), Some(if met { GOOD } else { WARN }))
                    }
                }
                PopPart::Leads => {
                    let opens: Vec<&str> = DOCTRINES.iter().filter(|x| x.requires.contains(&d.id)).map(|x| x.name).collect();
                    if opens.is_empty() { ("Opens nothing further.".into(), None) } else { (format!("Opens {}.", opens.join(", ")), None) }
                }
                PopPart::State => match st {
                    NodeState::Adopted => ("Adopted: your army has this.".into(), Some(GILT)),
                    NodeState::Ready => ("Open, and you have the points.".into(), Some(GOOD)),
                    NodeState::Dear => (format!("Open, but you have {} of {} points.", points.map_or(0, |p| p.points), d.cost), Some(WARN)),
                    NodeState::Locked => (format!("Adopt {} first.", missing(sim, d).join(" and ")), Some(INK_FAINT)),
                    NodeState::Fixed => ("Not taken. Doctrines are chosen on campaign.".into(), Some(INK_FAINT)),
                },
                PopPart::Button => match st {
                    NodeState::Ready => (format!("Adopt for {} pt", d.cost), Some(INK)),
                    NodeState::Dear => (format!("Needs {} pt", d.cost), Some(INK_FAINT)),
                    _ => ("Locked".into(), Some(INK_FAINT)),
                },
            }
        } else {
            continue;
        };
        set_text(&mut text, &v);
        if let Some(c) = c
            && color.0 != c
        {
            color.0 = c;
        }
    }
}

fn works_sheet(
    menu: Res<Menu>,
    s: Res<SimRes>,
    mut sheets: Query<(&Sheet, &mut Node)>,
    mut cards: Query<(&WorkCard, &mut BorderColor)>,
    mut states: Query<(&WorkState, &mut Text, &mut TextColor), Without<WorksTitle>>,
    mut title: Query<&mut Text, With<WorksTitle>>,
) {
    let town = match *menu {
        Menu::Build(t) => Some(t),
        _ => None,
    };
    for (sheet, mut node) in &mut sheets {
        if *sheet == Sheet::Works {
            show(&mut node, town.is_some());
        }
    }
    let (Some(t), Some(c)) = (town, s.sim.campaign.as_ref()) else {
        return;
    };
    let Some(town) = c.towns.get(t as usize) else {
        return;
    };
    let purse = c.purse[PLAYER.idx()];
    for mut text in &mut title {
        set_text(&mut text, &format!("Works at {}  ·  treasury {}, recruits {}", town.name, purse.money, purse.recruits));
    }
    let can_raise = town.has(Building::Barracks) || town.rank == 0;
    let state = |k: usize| -> (String, Color) {
        if k < 3 {
            let b = Building::ALL[k];
            if town.has(b) {
                ("Built".into(), GOOD)
            } else if town.works.is_some_and(|(w, ..)| w == b) {
                let left = town.works.map_or(0, |w| w.2);
                (format!("Building, {left} h left"), INK_SOFT)
            } else if purse.money >= b.cost() {
                (format!("{} money, {} h · click or key {}", b.cost(), b.hours(), k + 1), INK)
            } else {
                (format!("{} money, {} h · cannot afford", b.cost(), b.hours()), WARN)
            }
        } else {
            let arm = [Arm::Infantry, Arm::Cavalry, Arm::Artillery][k - 3];
            let (r, m, ..) = rl_sim::campaign::raise_cost(arm);
            if !can_raise {
                ("Needs a barracks here".into(), INK_FAINT)
            } else if purse.recruits >= r && purse.money >= m {
                (format!("{r} recruits, {m} money · click"), INK)
            } else {
                (format!("{r} recruits, {m} money · cannot afford"), WARN)
            }
        }
    };
    for (card, mut border) in &mut cards {
        let k = match card {
            WorkCard::Build(i) => *i,
            WorkCard::Raise(a) => 3 + *a as usize,
        };
        let c = if state(k).1 == INK { INK } else { RULE.with_alpha(0.5) };
        if *border != BorderColor::all(c) {
            *border = BorderColor::all(c);
        }
    }
    for (st, mut text, mut color) in &mut states {
        let (t, c) = state(st.0);
        set_text(&mut text, &t);
        color.0 = c;
    }
}

fn on_click(
    mut click: On<PointerClick>,
    docs: Query<&DocCard>,
    tabs: Query<&TreeTab>,
    works: Query<&WorkCard>,
    close: Query<(), With<Close>>,
    pop_close: Query<(), With<PopClose>>,
    pop_adopt: Query<(), With<PopAdopt>>,
    popup: Query<(), With<Popup>>,
    viewport: Query<(), With<Viewport>>,
    // ui: observers hear clicks in the main menu too, where there is no sim yet.
    If(s): If<Res<SimRes>>,
    mut menu: ResMut<Menu>,
    mut view: ResMut<TreeView>,
    mut orders: MessageWriter<Order>,
) {
    if click.button != PointerButton::Primary {
        return;
    }
    let e = click.entity;
    if close.contains(e) {
        click.propagate(false);
        *menu = Menu::None;
    } else if let Ok(tab) = tabs.get(e) {
        click.propagate(false);
        if view.tab != tab.0 {
            view.tab = tab.0;
            view.open = None;
        }
    } else if let Ok(card) = docs.get(e) {
        click.propagate(false);
        view.open = if view.open == Some(card.0) { None } else { Some(card.0) };
    } else if pop_close.contains(e) {
        click.propagate(false);
        view.open = None;
    } else if pop_adopt.contains(e) {
        click.propagate(false);
        if let Some(ix) = view.open
            && node_state(&s.sim, ix) == NodeState::Ready
        {
            orders.write(Order::Sim(Command::Adopt { side: PLAYER, doctrine: ix as u8 }));
        }
    } else if popup.contains(e) {
        click.propagate(false);
    } else if viewport.contains(e) {
        // A click on the bare tree puts the note away.
        click.propagate(false);
        view.open = None;
    } else if let Ok(card) = works.get(e) {
        click.propagate(false);
        let Menu::Build(town) = *menu else { return };
        let cmd = match *card {
            WorkCard::Build(i) => Command::Build { side: PLAYER, town, building: Building::ALL[i] },
            WorkCard::Raise(kind) => Command::Raise { side: PLAYER, town, kind },
        };
        orders.write(Order::Sim(cmd));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_doctrine_has_one_place_in_one_tree() {
        let mut seen = vec![0; DOCTRINES.len()];
        for (branch, ..) in TREES {
            for (ix, ..) in layout(branch).nodes {
                seen[ix] += 1;
            }
        }
        assert!(seen.iter().all(|&n| n == 1), "{seen:?}");
    }

    #[test]
    fn a_doctrine_sits_below_what_it_needs() {
        let view = TreeView::new();
        for (ix, d) in DOCTRINES.iter().enumerate() {
            for r in d.requires {
                let p = DOCTRINES.iter().position(|x| x.id == *r).unwrap();
                if view.place[p].0 == view.place[ix].0 {
                    assert!(view.place[p].1.y < view.place[ix].1.y, "{} above {}", d.id, r);
                }
            }
        }
    }

    #[test]
    fn cards_do_not_overlap() {
        let view = TreeView::new();
        for a in 0..DOCTRINES.len() {
            for b in a + 1..DOCTRINES.len() {
                let (ta, pa) = view.place[a];
                let (tb, pb) = view.place[b];
                if ta == tb {
                    let apart = (pa.x - pb.x).abs() >= CARD_W || (pa.y - pb.y).abs() >= CARD_H;
                    assert!(apart, "{} and {} overlap", DOCTRINES[a].id, DOCTRINES[b].id);
                }
            }
        }
    }

    #[test]
    fn drill_tree_hangs_from_quickstep() {
        let l = layout(Branch::InfantryDrill);
        let quick = DOCTRINES.iter().position(|d| d.id == "drill_quickstep").unwrap();
        let two = DOCTRINES.iter().position(|d| d.id == "drill_two_rank").unwrap();
        let at = |ix: usize| l.nodes.iter().find(|n| n.0 == ix).unwrap();
        assert_eq!(at(quick).2, 0);
        assert_eq!(at(two).2, 1);
        // Quickstep opens three doctrines, so it is centred over three columns.
        assert_eq!(at(quick).1, 1.5);
    }

    #[test]
    fn panning_stays_near_the_tree() {
        let view = TreeView::new();
        let size = Vec2::new(800.0, 400.0);
        let far = view.clamp(0, Vec2::new(-1.0e5, 1.0e5), size);
        assert!(far.x >= size.x - view.size[0].x - SLACK - 0.1);
        assert!(far.y <= SLACK.max(size.y - view.size[0].y + SLACK) + 0.1);
    }
}
