//! Motion for the paper HUD, so it feels handled rather than printed:
//! - buttons lift a little under the pointer;
//! - panels and rows slide in when they appear (`Appear`);
//! - a gilt or red edge glows and fades on news, or beats while it lasts
//!   (`Flash`);
//! - a turning rowel for things under way, such as a courier riding
//!   (`spinner`);
//! - gauges ease to their value, with a pale ghost lingering over what was
//!   just lost (`eased_gauge`);
//! - numbers count up to their value (`CountUp`);
//! - small bar charts that draw themselves left to right (`chart`).
//!
//! Everything here is opt-in, by component, and runs on real time so it
//! moves while the battle is paused. It only writes `UiTransform`,
//! `Outline`, widths and heights of its own nodes, and text it was given:
//! the panels' own systems keep their colours and contents. Offsets are in
//! logical pixels, so they scale with the HUD's `UiScale`.

use crate::hud::{theme::*, widgets::PaperButton};
use bevy::{picking::hover::Hovered, prelude::*};
use std::f32::consts::TAU;

pub fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        (
            lift,
            appear,
            flash,
            spin,
            ease_fill,
            ghost,
            count_up,
            draw_charts,
        )
            .chain()
            .after(crate::GameSet::Present),
    );
}

/// Ease out: quick at first, settling gently.
pub fn ease(k: f32) -> f32 {
    let k = k.clamp(0.0, 1.0);
    1.0 - (1.0 - k).powi(3)
}

/// Move `cur` toward `want` at `rate` per second, the same at any frame rate.
pub fn approach(cur: f32, want: f32, rate: f32, dt: f32) -> f32 {
    let v = cur + (want - cur) * (1.0 - (-rate * dt).exp());
    if (v - want).abs() < 1e-3 { want } else { v }
}

// ---------------------------------------------------------------- buttons

/// How far a button is lifted (0 resting, 1 under the pointer).
#[derive(Component, Default)]
pub struct Lift(f32);

fn lift(
    time: Res<Time<Real>>,
    mut q: Query<(&Hovered, &PaperButton, &mut Lift, &mut UiTransform)>,
) {
    let dt = time.delta_secs();
    for (h, b, mut l, mut t) in &mut q {
        let want = if h.get() && !b.disabled { 1.0 } else { 0.0 };
        if l.0 == want {
            continue;
        }
        l.0 = approach(l.0, want, 20.0, dt);
        t.translation = Val2::px(0.0, -1.5 * l.0);
        t.scale = Vec2::splat(1.0 + 0.03 * l.0);
    }
}

// ---------------------------------------------------------------- appear

/// Slide (and grow) in when the node is shown, or when `replay` is called.
/// The node's own translation should be zero (put centring on a parent).
#[derive(Component, Clone)]
pub struct Appear {
    /// Where it starts, in pixels from its place.
    pub from: Vec2,
    /// The scale it starts at.
    pub scale: f32,
    pub dur: f32,
    start: f32,
    pending: bool,
    shown: bool,
    done: bool,
}

impl Appear {
    pub fn slide(from: Vec2, dur: f32) -> Self {
        Self {
            from,
            scale: 1.0,
            dur,
            start: 0.0,
            pending: false,
            shown: false,
            done: true,
        }
    }
    pub fn with_scale(mut self, scale: f32) -> Self {
        self.scale = scale;
        self
    }
    /// Play it again from the start (new content in a reused row).
    pub fn replay(&mut self) {
        self.pending = true;
    }
    /// Play it again from somewhere else.
    pub fn replay_from(&mut self, from: Vec2) {
        self.from = from;
        self.pending = true;
    }
}

fn appear(time: Res<Time<Real>>, mut q: Query<(&Node, &mut Appear, &mut UiTransform)>) {
    let now = time.elapsed_secs();
    for (node, mut a, mut t) in &mut q {
        let vis = node.display != Display::None;
        if (vis && !a.shown) || a.pending {
            a.start = now;
            a.done = false;
            a.pending = false;
        }
        a.shown = vis;
        if a.done {
            continue;
        }
        let k = (now - a.start) / a.dur.max(1e-3);
        let e = ease(k);
        let off = a.from * (1.0 - e);
        t.translation = Val2::px(off.x, off.y);
        t.scale = Vec2::splat(a.scale + (1.0 - a.scale) * e);
        if k >= 1.0 {
            a.done = true;
        }
    }
}

// ---------------------------------------------------------------- flash

/// An outline that glows and fades (`fire`), or beats while `beat` is set.
/// Needs an `Outline` on the node.
#[derive(Component, Clone)]
pub struct Flash {
    pub color: Color,
    pub dur: f32,
    /// Keep beating, once a second or so, while this is set.
    pub beat: bool,
    start: f32,
    pending: bool,
    live: bool,
}

impl Flash {
    pub fn new(color: Color, dur: f32) -> Self {
        Self {
            color,
            dur,
            beat: false,
            start: 0.0,
            pending: false,
            live: false,
        }
    }
    pub fn fire(&mut self) {
        self.pending = true;
    }
    pub fn fire_in(&mut self, color: Color) {
        self.color = color;
        self.pending = true;
    }
}

fn flash(time: Res<Time<Real>>, mut q: Query<(&mut Flash, &mut Outline)>) {
    let now = time.elapsed_secs();
    for (mut f, mut o) in &mut q {
        if f.pending {
            f.start = now;
            f.live = true;
            f.pending = false;
        }
        if f.beat {
            let s = 0.5 + 0.5 * (now * TAU * 0.9).sin();
            o.color = f.color.with_alpha(f.color.alpha() * (0.25 + 0.6 * s));
            f.live = true;
            continue;
        }
        if !f.live {
            continue;
        }
        let k = (now - f.start) / f.dur.max(1e-3);
        if k >= 1.0 {
            o.color = Color::NONE;
            f.live = false;
        } else {
            // Up fast, then away slowly.
            let a = (k / 0.12).min(1.0) * (1.0 - ease((k - 0.12).max(0.0) / 0.88));
            o.color = f.color.with_alpha(f.color.alpha() * a);
        }
    }
}

/// An outline that `Flash` can light, starting dark.
pub fn glow_edge(width: f32) -> Outline {
    Outline {
        width: px(width),
        offset: px(1),
        color: Color::NONE,
    }
}

// ---------------------------------------------------------------- spinner

/// Turns the node, in radians a second.
#[derive(Component)]
pub struct Spin(pub f32);

fn spin(time: Res<Time<Real>>, mut q: Query<(&Spin, &Node, &mut UiTransform)>) {
    let now = time.elapsed_secs();
    for (s, n, mut t) in &mut q {
        if n.display != Display::None {
            // Steps, like a rowel turning, with a little ease between.
            let a = now * s.0;
            let step = TAU / 8.0;
            let whole = (a / step).floor();
            let frac = ease((a / step - whole) * 2.5);
            t.rotation = Rot2::radians((whole + frac) * step);
        }
    }
}

/// A spur rowel of eight points, the nearest dark and the rest fading, that
/// turns: something is under way. `tag` goes on the turning node.
pub fn spinner(p: &mut ChildSpawnerCommands, size: f32, color: Color, tag: impl Bundle) -> Entity {
    let d = (size * 0.22).max(2.0);
    let r = size * 0.5 - d * 0.5;
    p.spawn((
        Node {
            width: px(size),
            height: px(size),
            flex_shrink: 0.0,
            ..default()
        },
        Spin(TAU * 0.9),
        Pickable::IGNORE,
        tag,
    ))
    .with_children(|s| {
        for i in 0..8 {
            let a = i as f32 / 8.0 * TAU;
            let fade = 1.0 - i as f32 / 9.0;
            s.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    left: px(size * 0.5 + r * a.sin() - d * 0.5),
                    top: px(size * 0.5 - r * a.cos() - d * 0.5),
                    width: px(d),
                    height: px(d),
                    border_radius: BorderRadius::all(px(d)),
                    ..default()
                },
                BackgroundColor(color.with_alpha(color.alpha() * fade)),
                Pickable::IGNORE,
            ));
        }
    })
    .id()
}

// ---------------------------------------------------------------- gauges

/// A gauge fill that eases to `target` (0..1). Change `key` when the gauge
/// starts showing something else, so it jumps instead of sliding.
#[derive(Component, Default)]
pub struct EaseFill {
    pub target: f32,
    pub key: u64,
    shown: f32,
    seen: Option<u64>,
}

impl EaseFill {
    pub fn set(&mut self, target: f32, key: u64) {
        let t = target.clamp(0.0, 1.0);
        if self.target != t {
            self.target = t;
        }
        if self.key != key {
            self.key = key;
        }
    }
}

/// The pale bar behind a fill showing what was just lost.
#[derive(Component)]
pub struct Ghost {
    of: Entity,
    shown: f32,
    hold: f32,
}

fn ease_fill(time: Res<Time<Real>>, mut q: Query<(&mut EaseFill, &mut Node)>) {
    let dt = time.delta_secs();
    for (mut f, mut node) in &mut q {
        let f = &mut *f;
        if f.seen != Some(f.key) {
            f.seen = Some(f.key);
            f.shown = f.target;
        } else if f.shown == f.target {
            continue;
        } else {
            f.shown = approach(f.shown, f.target, 7.0, dt);
        }
        let w = percent(100.0 * f.shown);
        if node.width != w {
            node.width = w;
        }
    }
}

fn ghost(
    time: Res<Time<Real>>,
    fills: Query<&EaseFill>,
    mut q: Query<(&mut Ghost, &mut Node), Without<EaseFill>>,
) {
    let dt = time.delta_secs();
    for (mut g, mut node) in &mut q {
        let Ok(f) = fills.get(g.of) else { continue };
        if f.seen != Some(f.key) || f.shown >= g.shown {
            // Gaining, or something new: no ghost.
            g.shown = f.shown;
            g.hold = 0.0;
        } else {
            // Losing: hang on a moment, then sink after the fill.
            g.hold += dt;
            if g.hold > 0.6 {
                g.shown = approach(g.shown, f.shown, 2.5, dt);
            }
        }
        let w = percent(100.0 * g.shown);
        if node.width != w {
            node.width = w;
        }
    }
}

/// A gauge like `theme::gauge`, whose fill eases and leaves a ghost of the
/// losses. The fill carries `EaseFill` and `tag`: set its target, and its
/// colour as before.
pub fn eased_gauge(
    parent: &mut ChildSpawnerCommands,
    width: Val,
    height: f32,
    color: Color,
    tag: impl Bundle,
) {
    parent
        .spawn((
            Node {
                width,
                height: px(height),
                border: UiRect::all(px(1)),
                border_radius: BorderRadius::all(px(2)),
                ..default()
            },
            BackgroundColor(PAPER_DEEP),
            BorderColor::all(RULE.with_alpha(0.7)),
        ))
        .with_children(|t| {
            let ghost = t
                .spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        width: percent(0),
                        height: percent(100),
                        ..default()
                    },
                    BackgroundColor(BAD.with_alpha(0.45)),
                ))
                .id();
            let fill = t
                .spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        width: percent(0),
                        height: percent(100),
                        ..default()
                    },
                    BackgroundColor(color),
                    EaseFill::default(),
                    tag,
                ))
                .id();
            t.commands().entity(ghost).insert(Ghost {
                of: fill,
                shown: 0.0,
                hold: 0.0,
            });
        });
}

// ---------------------------------------------------------------- numbers

/// Text that counts up to `to` when shown, or when `replay` is called.
#[derive(Component)]
pub struct CountUp {
    pub to: f64,
    pub dur: f32,
    pub fmt: fn(f64) -> String,
    start: f32,
    pending: bool,
    from: f64,
    last: String,
}

impl CountUp {
    pub fn new(dur: f32, fmt: fn(f64) -> String) -> Self {
        Self {
            to: 0.0,
            dur,
            fmt,
            start: f32::MIN,
            pending: false,
            from: 0.0,
            last: String::new(),
        }
    }
    /// Count from nothing again.
    pub fn replay(&mut self) {
        self.pending = true;
        self.from = 0.0;
    }
    pub fn set(&mut self, to: f64) {
        if self.to != to {
            self.to = to;
        }
    }
}

fn count_up(time: Res<Time<Real>>, mut q: Query<(&mut CountUp, &mut Text)>) {
    let now = time.elapsed_secs();
    for (mut c, mut text) in &mut q {
        if c.pending {
            c.pending = false;
            c.start = now;
        }
        let k = (now - c.start) / c.dur.max(1e-3);
        let v = c.from + (c.to - c.from) * ease(k) as f64;
        let s = (c.fmt)(v);
        if s != c.last {
            text.0.clone_from(&s);
            c.last = s;
        }
    }
}

/// Whole numbers with thousands marks, for `CountUp`.
pub fn whole(v: f64) -> String {
    thousands(v.round().max(0.0) as u32)
}

// ---------------------------------------------------------------- charts

/// A small bar chart: for each column, one bar per series side by side, in
/// the series' colours. Set `series` (values of any scale) and it redraws,
/// drawing itself in left to right after `replay`.
#[derive(Component)]
pub struct Chart {
    pub series: Vec<(Color, Vec<f32>)>,
    pub dur: f32,
    start: f32,
    pending: bool,
    drawn: bool,
}

impl Chart {
    pub fn replay(&mut self) {
        self.pending = true;
    }
}

#[derive(Component)]
struct ChartBar {
    col: usize,
    series: usize,
}

/// A chart of `cols` columns and `series` bars a column. `tag` goes on the
/// chart node, which carries `Chart`.
pub fn chart(
    p: &mut ChildSpawnerCommands,
    width: f32,
    height: f32,
    cols: usize,
    series: usize,
    tag: impl Bundle,
) -> Entity {
    p.spawn((
        Node {
            width: px(width),
            height: px(height),
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::FlexEnd,
            column_gap: px(1),
            border: UiRect::bottom(px(1)),
            ..default()
        },
        BorderColor::all(RULE.with_alpha(0.7)),
        Chart {
            series: Vec::new(),
            dur: 0.9,
            start: f32::MIN,
            pending: false,
            drawn: false,
        },
        tag,
    ))
    .with_children(|c| {
        for col in 0..cols {
            c.spawn(Node {
                flex_grow: 1.0,
                height: percent(100),
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::FlexEnd,
                ..default()
            })
            .with_children(|b| {
                for s in 0..series {
                    b.spawn((
                        Node {
                            flex_grow: 1.0,
                            height: percent(0),
                            ..default()
                        },
                        BackgroundColor(Color::NONE),
                        ChartBar { col, series: s },
                    ));
                }
            });
        }
    })
    .id()
}

fn draw_charts(
    time: Res<Time<Real>>,
    mut charts: Query<(Entity, &mut Chart)>,
    kids: Query<&Children>,
    mut bars: Query<(&ChartBar, &mut Node, &mut BackgroundColor)>,
) {
    let now = time.elapsed_secs();
    for (e, mut c) in &mut charts {
        if c.pending {
            c.pending = false;
            c.start = now;
            c.drawn = false;
        }
        let k = (now - c.start) / c.dur.max(1e-3);
        if c.drawn && !c.is_changed() {
            continue;
        }
        let cols = kids.get(e).map_or(0, |k| k.len());
        let top = c
            .series
            .iter()
            .flat_map(|(_, v)| v.iter().copied())
            .fold(0.0f32, f32::max)
            .max(1e-6);
        for d in kids.iter_descendants(e) {
            let Ok((bar, mut node, mut bg)) = bars.get_mut(d) else {
                continue;
            };
            let (color, v) = c
                .series
                .get(bar.series)
                .map_or((Color::NONE, 0.0), |(col, vs)| {
                    // The last `cols` values, right-aligned.
                    let skip = vs.len().saturating_sub(cols);
                    let i = (bar.col + vs.len().min(cols)).checked_sub(cols);
                    (
                        *col,
                        i.and_then(|i| vs.get(skip + i)).copied().unwrap_or(0.0),
                    )
                });
            // Each column rises a little after the one before it.
            let lag = bar.col as f32 / cols.max(1) as f32 * 0.6;
            let grow = ease((k - lag) / 0.4);
            let h = percent(100.0 * v / top * grow);
            if node.height != h {
                node.height = h;
            }
            if bg.0 != color {
                bg.0 = color;
            }
        }
        if k >= 1.0 {
            c.drawn = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn easing_settles_where_it_should() {
        assert_eq!(ease(0.0), 0.0);
        assert_eq!(ease(1.0), 1.0);
        assert_eq!(ease(2.0), 1.0);
        assert!(ease(0.5) > 0.5, "eases out");
        let mut v = 0.0;
        for _ in 0..240 {
            v = approach(v, 1.0, 7.0, 1.0 / 60.0);
        }
        assert_eq!(v, 1.0, "approach arrives, not just nears");
        // The same distance in the same time at any frame rate.
        let (mut a, mut b) = (0.0, 0.0);
        for _ in 0..30 {
            a = approach(a, 1.0, 3.0, 1.0 / 30.0);
        }
        for _ in 0..144 {
            b = approach(b, 1.0, 3.0, 1.0 / 144.0);
        }
        assert!((a - b).abs() < 0.01, "{a} vs {b}");
    }
}
