//! One tooltip that follows the cursor: the [`Tip`] of the HUD element under
//! it (after a short pause), or, over the field, the unit or town there.
//!
//! It grows as the pointer rests. First a title and a line or two; rest a
//! little longer on anything with a [`Lore`] entry (an order button, a gauge,
//! the weather, a unit's formation, an overlay) and it opens out with how it
//! works in the game, the numbers from the rules, and a note on the period.

use super::{HudFonts, HudPointer, Lore, Tip, roster::unit_tip, set_text, show, theme::*, unit_at};
use crate::{
    AppState, GameSet, Origin,
    camera::cursor_ground,
    input::PLAYER,
    lore,
    overlay::{Kind, Overlays},
    sim_bridge::SimRes,
};
use bevy::{
    picking::{hover::HoverMap, pointer::PointerId},
    prelude::*,
};
use rl_core::{Fx, V2};
use rl_sim::{Battalion, Morale, Sim};

pub fn plugin(app: &mut App) {
    app.init_resource::<HoveredLore>().add_systems(OnEnter(AppState::Battle), setup).add_systems(Update, update.in_set(GameSet::Present));
}

#[derive(Component)]
struct Tooltip;

#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum Part {
    Title,
    Body,
    Game,
    Period,
    Hint,
}

/// Seconds the pointer rests on a HUD element before its tip shows.
const DELAY: f32 = 0.35;
/// Seconds of rest before the tip opens out with the lore.
const EXPAND: f32 = 1.2;

fn setup(mut commands: Commands, fonts: Res<HudFonts>) {
    commands
        .spawn((
            paper(Node {
                position_type: PositionType::Absolute,
                max_width: px(380),
                padding: UiRect::axes(px(10), px(6)),
                flex_direction: FlexDirection::Column,
                display: Display::None,
                ..default()
            }),
            Tooltip,
            GlobalZIndex(1000),
            Pickable::IGNORE,
        ))
        .with_children(|t| {
            t.spawn((label(&fonts.title, "", 15.0, INK), Part::Title, Pickable::IGNORE));
            t.spawn((label(&fonts.body, "", 14.0, INK), Part::Body, Pickable::IGNORE));
            t.spawn((label(&fonts.body, "", 13.0, INK), Part::Game, Node { margin: UiRect::top(px(5)), width: percent(100), ..default() }, Pickable::IGNORE));
            t.spawn((label(&fonts.body, "", 13.0, INK_SOFT), Part::Period, Node { margin: UiRect::top(px(4)), width: percent(100), ..default() }, Pickable::IGNORE));
            t.spawn((label(&fonts.body, "", 11.0, INK_FAINT), Part::Hint, Node { margin: UiRect::top(px(3)), ..default() }, Pickable::IGNORE));
        });
}

/// What the tooltip says. Empty parts are hidden.
#[derive(Default, PartialEq)]
pub struct TipText {
    pub title: String,
    pub body: String,
    pub game: String,
    pub period: String,
    pub hint: String,
    /// The handbook article the tip is drawn from, if any.
    pub key: Option<&'static str>,
}

/// The handbook article of what the tooltip is showing (HUD or field), so
/// F1 can open the book there.
#[derive(Resource, Default)]
pub struct HoveredLore(pub Option<&'static str>);

impl TipText {
    /// From a HUD tip (its first line, if short, is the title) and a lore key.
    fn from_hud(tip: Option<&str>, key: Option<&str>, sim: &Sim, expanded: bool) -> TipText {
        let mut t = TipText::default();
        let entry = key.and_then(lore::entry);
        if let Some(tip) = tip.filter(|t| !t.is_empty()) {
            let (first, rest) = tip.split_once('\n').unwrap_or((tip, ""));
            if entry.is_none() && !rest.is_empty() && first.len() <= 48 {
                t.title = first.into();
                t.body = rest.into();
            } else {
                t.body = tip.into();
            }
        }
        if let Some(e) = entry {
            t.title = e.title.into();
            if t.body.is_empty() {
                t.body = e.tip.into();
            } else if !t.body.contains(e.tip) && !e.tip.is_empty() && !same_gist(&t.body, e.tip) {
                t.body = format!("{}\n{}", t.body, e.tip);
            }
            t.lore(e, sim, expanded);
            t.hint = if expanded { "Right-click to read it in the handbook".into() } else { "Rest here to read more · right-click for the handbook".into() };
        }
        t
    }

    /// Open out with the entry's mechanics, numbers and period note.
    fn lore(&mut self, e: &'static lore::Entry, sim: &Sim, expanded: bool) {
        self.key = Some(e.key);
        if expanded {
            self.game = e.game.into();
            if let Some(n) = lore::live(e.key, sim, PLAYER) {
                self.game = format!("{}\n{n}", self.game);
            }
            self.period = e.period.into();
        } else {
            self.hint = "Rest here to read more".into();
        }
    }
}

/// Two short texts that start the same way say the same thing.
fn same_gist(a: &str, b: &str) -> bool {
    let a: String = a.chars().take(16).collect::<String>().to_lowercase();
    let b: String = b.chars().take(16).collect::<String>().to_lowercase();
    a == b
}

/// Our unit, in full, with its formation's lore.
fn ours(sim: &Sim, b: &Battalion, expanded: bool) -> TipText {
    let all = unit_tip(sim, b);
    let (title, body) = all.split_once('\n').unwrap_or((&all, ""));
    let mut t = TipText { title: title.into(), body: body.into(), ..default() };
    let ago_s = sim.tick.saturating_sub(b.last_fire_in) / rl_sim::TICKS_PER_SEC as u64;
    if b.last_fire_in > 0 && ago_s < 15 {
        t.body += "\nUnder fire";
    }
    if sim.campaign.is_some() {
        t.body += if b.supplied { "\nIn supply" } else { "\nOut of supply: eating from the packs, then foraging" };
    }
    let key = lore::unit_key(b);
    if let Some(e) = lore::entry(key) {
        t.lore(e, sim, expanded);
    }
    t
}

/// An enemy unit as it looks from here, and what we know of it.
fn theirs(sim: &Sim, b: &Battalion, expanded: bool) -> TipText {
    let men = (b.alive + 25) / 50 * 50;
    let state = if b.morale == Morale::Routing { ", running" } else { "" };
    let mut t = TipText {
        title: b.name.clone(),
        body: format!("The enemy: about {men} {} in {}{state}", arm_name(b.kind).to_lowercase(), b.formation.name()),
        ..default()
    };
    if let Some(c) = sim.belief[PLAYER.idx()].iter().find(|c| c.bn == b.id) {
        let mins = sim.tick.saturating_sub(c.seen) / (60 * rl_sim::TICKS_PER_SEC as u64);
        t.body += &if mins == 0 { "\nReported to headquarters just now".to_string() } else { format!("\nLast reported to headquarters {mins} min ago") };
    } else {
        t.body += "\nNot yet reported to headquarters";
    }
    let (reach, _) = crate::overlay::reach(sim, b.side, b.kind);
    if reach > 0.0 {
        t.body += &format!("\nIts fire reaches about {reach:.0} m (the red arc)");
    }
    let key = lore::unit_key(b);
    if let Some(e) = lore::entry(key) {
        t.lore(e, sim, expanded);
    }
    t
}

/// A town.
fn town(sim: &Sim, p: Vec2, expanded: bool) -> Option<TipText> {
    let c = sim.campaign.as_ref()?;
    let t = c.towns.iter().find(|t| Vec2::from(t.pos.to_f32()).distance(p) < 160.0)?;
    let kind = ["Town", "Village", "Hamlet"][t.rank.min(2) as usize];
    let holder = t.owner.map_or("nobody".to_string(), |s| format!("the {}", side_name(s)));
    let mut out = format!("{kind}, held by {holder}, garrison {}", t.garrison);
    let built: Vec<&str> = rl_sim::campaign::Building::ALL.iter().filter(|b| t.has(**b)).map(|b| b.name()).collect();
    if !built.is_empty() {
        out += &format!("\nBuilt: {}", built.join(", "));
    }
    if let Some((b, side, left)) = t.works {
        out += &format!("\nThe {} are building a {} ({left} h left)", side_name(side), b.name());
    }
    // territory: why it is or is not falling, and what it would take.
    let ti = c.towns.iter().position(|o| std::ptr::eq(o, t)).unwrap_or(0) as u32;
    match sim.town_state(ti) {
        Some(rl_sim::territory::TownState::Quiet) | None => {}
        Some(st) => out += &format!("\n{}", st.describe(side_name)),
    }
    if t.owner != Some(PLAYER) {
        out += &format!("\nTo take it: more foot or guns than its garrison, alone within {} m, for {} h", rl_sim::campaign::HOLD_M, t.capture_hours());
    }
    if let Some(k) = c.province_of(ti) {
        let pr = &c.provinces[k];
        let holder = pr.owner.map_or("held by nobody".to_string(), |s| format!("held by the {}", side_name(s)));
        out += &format!("\n{} {} ({holder})", if pr.seat == ti { "Seat of" } else { "In" }, pr.name);
    }
    let mut tip = TipText { title: t.name.clone(), body: out, ..default() };
    if let Some(e) = lore::entry(if t.siege.is_some() { "siege" } else { "town" }) {
        tip.lore(e, sim, expanded);
    }
    Some(tip)
}

/// Bare ground, when the ground or supply map is shown: what it is like.
fn ground(sim: &Sim, p: Vec2, shown: Option<Kind>, expanded: bool) -> Option<TipText> {
    let key = match shown? {
        Kind::Ground => "going",
        Kind::Supply => "forage",
        Kind::Hold => return region(sim, p),
        _ => return None,
    };
    let at = V2::new(Fx::from_num(p.x), Fx::from_num(p.y));
    let w = &sim.world;
    let g = w.ground_at(at);
    if g.is_water() {
        return None;
    }
    let mut name = g.name().to_string();
    if let Some(c) = name.get_mut(0..1) {
        c.make_ascii_uppercase();
    }
    let going = w.going_in(at, &sim.weather.conditions());
    let mut t = TipText {
        title: name,
        body: format!(
            "Going {going}% of open grass · cover {}% · forage {}% of a day's bread",
            w.cover_percent(at),
            w.forage_percent(at)
        ),
        ..default()
    };
    if let Some(e) = lore::entry(key) {
        t.lore(e, sim, expanded);
    }
    Some(t)
}

/// territory: the region under the cursor, who holds it, and why it is or
/// is not changing hands.
fn region(sim: &Sim, p: Vec2) -> Option<TipText> {
    let c = sim.campaign.as_ref()?;
    let k = c.region_map.at_m(p.x, p.y)?;
    let r = &c.regions[k as usize];
    let holder = r.owner.map_or("nobody".to_string(), |s| format!("the {}", side_name(s)));
    let mut body = format!("Held by {holder} · {:.1} km²", r.km2());
    if let Some(st) = sim.region_state(k)
        && st != rl_sim::territory::RegionState::Quiet
    {
        body += &format!("\n{}", st.describe(side_name, |t| c.towns[t as usize].name.clone()));
    }
    if r.town.is_none() && r.owner != Some(PLAYER) {
        body += &format!(
            "\nTo take it: {} formed men or more, alone in it, for {} min",
            rl_sim::territory::REGION_MIN_MEN,
            r.take_minutes()
        );
    }
    if let Some(pk) = r.province {
        let pr = &c.provinces[pk as usize];
        let ph = pr.owner.map_or("held by nobody".to_string(), |s| format!("held by the {}", side_name(s)));
        body += &format!("\nIn {} ({ph})", pr.name);
    }
    let mut title = r.name.clone();
    if let Some(ch) = title.get_mut(0..1) {
        ch.make_ascii_uppercase();
    }
    Some(TipText { title, body, ..default() })
}

/// What the field shows under the cursor, and an id for it (so resting on
/// the same thing can open the tip out).
fn field_tip(sim: &Sim, x: f32, y: f32, shown: Option<Kind>, expanded: bool) -> Option<(u64, TipText)> {
    let p = Vec2::new(x, y);
    if let Some(b) = unit_at(sim, x, y) {
        let t = if b.side == PLAYER { ours(sim, b, expanded) } else { theirs(sim, b, expanded) };
        return Some((b.id as u64, t));
    }
    if let Some(t) = town(sim, p, expanded) {
        return Some((1 << 40, t));
    }
    // Bare ground: the same tip while the cursor stays within ~30 m.
    let cell = ((x / 30.0) as i64 as u64 & 0xFFFFF) << 20 | ((y / 30.0) as i64 as u64 & 0xFFFFF);
    ground(sim, p, shown, expanded).map(|t| (1 << 41 | cell, t))
}

fn update(
    hover: Res<HoverMap>,
    tips: Query<(Option<&Tip>, Option<&Lore>)>,
    parents: Query<&ChildOf>,
    hp: Res<HudPointer>,
    ov: Res<Overlays>,
    s: Res<SimRes>,
    origin: Res<Origin>,
    time: Res<Time>,
    ui_scale: Res<UiScale>,
    windows: Query<&Window>,
    cams: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    mut tooltip: Query<(&mut Node, &ComputedNode), With<Tooltip>>,
    mut parts: Query<(&Part, &mut Text, &mut Node), Without<Tooltip>>,
    mut rest: Local<(Option<u64>, f32)>,
    mut hovered: ResMut<HoveredLore>,
) {
    let Ok((mut node, computed)) = tooltip.single_mut() else {
        return;
    };
    let Ok(win) = windows.single() else { return };
    let Some(cursor) = win.cursor_position() else {
        show(&mut node, false);
        return;
    };
    // The nearest tip and lore up the tree from anything under the pointer.
    let hud = hover.get(&PointerId::Mouse).and_then(|hits| {
        hits.keys().find_map(|&e| {
            let (mut tip, mut key, mut found) = (None, None, None);
            let mut at = Some(e);
            let mut depth = 0;
            while let Some(x) = at {
                if let Ok((t, l)) = tips.get(x) {
                    if tip.is_none()
                        && let Some(t) = t.filter(|t| !t.0.is_empty())
                    {
                        tip = Some(t.0.clone());
                        found.get_or_insert(x);
                    }
                    if key.is_none()
                        && let Some(l) = l
                    {
                        key = Some(l.0);
                        found.get_or_insert(x);
                    }
                }
                // Lore belongs to the element itself, not to a panel far up.
                if found.is_some() && depth > 2 {
                    break;
                }
                depth += 1;
                at = parents.get(x).ok().map(|p| p.parent());
            }
            found.map(|f| (f, tip, key))
        })
    });
    let now = time.elapsed_secs();
    let rested = |rest: &mut (Option<u64>, f32), id: u64| {
        if rest.0 != Some(id) {
            *rest = (Some(id), now);
        }
        now - rest.1
    };
    let tip = if let Some((e, tip, key)) = hud {
        let r = rested(&mut rest, e.to_bits());
        (r >= DELAY).then(|| TipText::from_hud(tip.as_deref(), key, &s.sim, r >= EXPAND))
    } else if hp.over_ui || hp.targeting.is_some() {
        rest.0 = None;
        None
    } else {
        let at = cursor_ground(&windows, &cams, &s.sim.world, &origin);
        let shown = ov.shown();
        match at.and_then(|(x, y)| field_tip(&s.sim, x, y, shown, false)) {
            Some((id, t)) => {
                let r = rested(&mut rest, id);
                if r >= EXPAND { at.and_then(|(x, y)| field_tip(&s.sim, x, y, shown, true)).map(|(_, t)| t) } else { Some(t) }
            }
            None => {
                rest.0 = None;
                None
            }
        }
    };
    show(&mut node, tip.is_some());
    let key = tip.as_ref().and_then(|t| t.key);
    if hovered.0 != key {
        hovered.0 = key;
    }
    let Some(tip) = tip else { return };
    // Opened out, the tip has a fixed measure, so long paragraphs wrap
    // inside the paper instead of spilling below it.
    let width = if tip.game.is_empty() { Val::Auto } else { px(380) };
    if node.width != width {
        node.width = width;
    }
    for (part, mut text, mut n) in &mut parts {
        let s = match part {
            Part::Title => &tip.title,
            Part::Body => &tip.body,
            Part::Game => &tip.game,
            Part::Period => &tip.period,
            Part::Hint => &tip.hint,
        };
        show(&mut n, !s.is_empty());
        set_text(&mut text, s);
    }
    // Beside the cursor, flipped to stay on screen. Node positions are in
    // scaled UI units; the cursor is in logical pixels.
    let k = ui_scale.0.max(0.1);
    let size = computed.size() * computed.inverse_scale_factor();
    let cursor = cursor / k;
    let (w, h) = (win.width() / k, win.height() / k);
    let x = if cursor.x + 18.0 + size.x > w { cursor.x - 12.0 - size.x } else { cursor.x + 18.0 };
    let y = if cursor.y + 20.0 + size.y > h { cursor.y - 8.0 - size.y } else { cursor.y + 20.0 };
    node.left = px(x.max(0.0));
    node.top = px(y.max(0.0));
}
