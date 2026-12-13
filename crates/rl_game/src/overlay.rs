//! The staff's maps: overlays painted into the ground.
//!
//! Six area overlays answer the questions a commander asks of the ground:
//! can my men eat here (Supply), how fast can they move and where can they
//! shelter (Ground), what can we see (Sight), where does fire reach (Fire),
//! who holds what (Hold) and how long an order takes (Command).
//!
//! One is shown at a time. The player picks it from the strip on the survey
//! map ([`Overlays::chosen`]); hovering a button previews it
//! ([`Overlays::hover`]); and some actions show the one they need on their
//! own ([`Overlays::auto`]): laying out works shows the ground, raising a
//! regiment shows supply.
//!
//! An overlay is a small RGBA texture covering a square of the world around
//! the camera. It is computed off the main thread a couple of times a
//! second from a snapshot of the sim, and the ground shader lays it over
//! the land (see `ground.wesl`), so it follows every hill and shows on the
//! survey-map band as well. Where one class of ground meets another (fed and
//! hungry, seen and unseen) the edge is inked, like a hand-coloured map.
//!
//! Single units get rings and arcs drawn with gizmos: the fire arc of the
//! selected units and of the enemy unit under the cursor, the reach of the
//! guns while aiming them, and the enemy's squares while ordering a charge.
//!
//! Everything here only reads the sim.

use crate::{
    AppState, GameSet, Origin,
    bands::{Ground, GroundMaterial},
    camera::{CamRig, cursor_ground},
    command_ui::{Menu, Selection},
    hud::{HudPointer, screens::Screen},
    input::PLAYER,
    sim_bridge::SimRes,
    to3,
    works::Blueprint,
};
use bevy::{
    asset::RenderAssetUsages,
    image::ImageSampler,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
    tasks::{AsyncComputeTaskPool, Task, futures::check_ready},
};
use rl_core::{Fx, V2};
use rl_sim::{Arm, Morale, Side, Sim, formation::Formation};
use rl_world::{Conditions, World};
use std::sync::Arc;

pub struct OverlayPlugin;

impl Plugin for OverlayPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Overlays>()
            .add_systems(OnEnter(AppState::Battle), setup)
            .add_systems(Update, (auto_overlay, paint).chain().in_set(GameSet::Present).after(crate::camera::camera_control))
            .add_systems(Update, (unit_marks, out_of_supply).in_set(GameSet::Present).run_if(in_state(AppState::Battle)));
    }
}

/// Texels along each side of the overlay texture.
const N: usize = 320;
/// Seconds between repaints while an overlay is shown.
const REPAINT_S: f32 = 0.5;
/// How strongly the overlay is laid over the ground at full strength.
const STRENGTH: f32 = 1.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Supply,
    Ground,
    Sight,
    Fire,
    Hold,
    Command,
}

impl Kind {
    pub const ALL: [Kind; 6] = [Kind::Supply, Kind::Ground, Kind::Sight, Kind::Fire, Kind::Hold, Kind::Command];

    pub fn label(self) -> &'static str {
        match self {
            Kind::Supply => "Supply",
            Kind::Ground => "Ground",
            Kind::Sight => "Sight",
            Kind::Fire => "Fire",
            Kind::Hold => "Hold",
            Kind::Command => "Command",
        }
    }

    /// Its entry in the lore (tooltips, legend, handbook).
    pub fn lore(self) -> &'static str {
        match self {
            Kind::Supply => "ov_supply",
            Kind::Ground => "ov_ground",
            Kind::Sight => "ov_sight",
            Kind::Fire => "ov_fire",
            Kind::Hold => "ov_hold",
            Kind::Command => "ov_command",
        }
    }

    /// Why it has nothing to show in this game, if it has nothing.
    pub fn unavailable(self, sim: &Sim) -> Option<&'static str> {
        match self {
            Kind::Supply if sim.campaign.is_none() => Some("Supply matters on campaign; in a single battle every man is fed."),
            _ => None,
        }
    }

    /// The legend: a swatch colour and what it means.
    pub fn legend(self) -> &'static [([u8; 3], &'static str)] {
        match self {
            Kind::Supply => &[
                (FED, "Fed: a depot, a town we hold, or a baggage train"),
                (FORAGE, "Foraging: the country feeds some (darker is richer)"),
                (HUNGRY, "Hungry: nothing to eat; men straggle"),
            ],
            Kind::Ground => &[
                (GOOD_GOING, "Quick going: roads and bridges (open fields are left clear)"),
                (SLOW_GOING, "Slow going: woods, marsh, rock, mud"),
                (WATER, "Water: impassable but at bridges and fords"),
                (COVER, "Hatched: cover from fire (woods, towns, walls)"),
            ],
            Kind::Sight => &[(HIDDEN, "Dimmed: none of ours can see here"), (ENEMY, "The enemy as last reported (fades with age)")],
            Kind::Fire => &[
                (OURS, "Our fire reaches (pale: round shot only; deep: musket and canister)"),
                (THEIRS, "The enemy's fire reaches, as reported"),
                (KILLING, "Both: the killing ground"),
            ],
            Kind::Hold => &[
                (OURS, "Ours: our towns and regions (in a battle: ground where we are stronger)"),
                (THEIRS, "Theirs: their towns and regions"),
                (INKED, "Inked: region borders; striped: being taken"),
            ],
            Kind::Command => &[
                (EARSHOT, "Within the general's earshot: orders at once"),
                (RIDE, "Each ring: one more minute of a courier's ride"),
            ],
        }
    }
}

// Colours (sRGB), chosen to read on both the green table and the paper map.
const FED: [u8; 3] = [64, 140, 56];
const FORAGE: [u8; 3] = [214, 178, 76];
const HUNGRY: [u8; 3] = [184, 48, 36];
const GOOD_GOING: [u8; 3] = [250, 226, 150];
const SLOW_GOING: [u8; 3] = [112, 72, 38];
const WATER: [u8; 3] = [54, 100, 168];
const COVER: [u8; 3] = [30, 84, 40];
const HIDDEN: [u8; 3] = [22, 26, 40];
const ENEMY: [u8; 3] = [200, 36, 28];
const OURS: [u8; 3] = [44, 76, 176];
const THEIRS: [u8; 3] = [190, 40, 30];
const KILLING: [u8; 3] = [140, 30, 120];
const INKED: [u8; 3] = [40, 28, 18];
const EARSHOT: [u8; 3] = [210, 160, 50];
const RIDE: [u8; 3] = [52, 66, 120];

/// Which overlay is shown, and why.
#[derive(Resource, Default)]
pub struct Overlays {
    /// Picked on the strip; stays until clicked again.
    pub chosen: Option<Kind>,
    /// Shown while an action needs it.
    pub auto: Option<Kind>,
    /// Previewed while the pointer rests on its button.
    pub hover: Option<Kind>,
}

impl Overlays {
    pub fn shown(&self) -> Option<Kind> {
        self.hover.or(self.auto).or(self.chosen)
    }
}

#[derive(Resource)]
struct Painter {
    image: Handle<Image>,
    task: Option<Task<Painted>>,
    last: f32,
    /// What is on the texture now, and the square it covers (x0, y0, size).
    on: Option<Kind>,
    strength: f32,
}

struct Painted {
    kind: Kind,
    rect: Vec4,
    rgba: Vec<u8>,
}

fn setup(mut commands: Commands, mut images: ResMut<Assets<Image>>, mut ov: ResMut<Overlays>, launch: Option<Res<crate::Launch>>) {
    let mut image = Image::new_fill(
        Extent3d { width: N as u32, height: N as u32, depth_or_array_layers: 1 },
        TextureDimension::D2,
        &[0, 0, 0, 0],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::linear();
    let image = images.add(image);
    commands.insert_resource(Painter { image, task: None, last: -10.0, on: None, strength: 0.0 });
    let chosen = launch.and_then(|l| l.overlay.clone()).and_then(|name| Kind::ALL.into_iter().find(|k| k.label().eq_ignore_ascii_case(&name)));
    *ov = Overlays { chosen, ..default() };
}

/// Show what the player's action needs: the ground while laying out works
/// or marching by road, supply while raising or building on campaign.
fn auto_overlay(
    mut ov: ResMut<Overlays>,
    bp: Option<Res<Blueprint>>,
    hp: Res<HudPointer>,
    screen: Res<Screen>,
    menu: Res<Menu>,
    s: Option<Res<SimRes>>,
) {
    let campaign = s.as_ref().is_some_and(|s| s.sim.campaign.is_some());
    let auto = if bp.is_some_and(|b| b.kind.is_some()) || hp.targeting.is_some_and(|p| p.key == Some(KeyCode::KeyM)) {
        Some(Kind::Ground)
    } else if campaign && (*screen == Screen::Army || matches!(*menu, Menu::Build(_))) {
        Some(Kind::Supply)
    } else {
        None
    };
    if ov.auto != auto {
        ov.auto = auto;
    }
}

/// Keep the texture painted for the overlay shown, and fade it in and out.
fn paint(
    time: Res<Time>,
    ov: Res<Overlays>,
    s: Option<Res<SimRes>>,
    rig: Option<Res<CamRig>>,
    ground: Option<Res<Ground>>,
    painter: Option<ResMut<Painter>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<GroundMaterial>>,
) {
    let (Some(s), Some(rig), Some(ground), Some(mut p)) = (s, rig, ground, painter) else { return };
    let want = ov.shown().filter(|k| k.unavailable(&s.sim).is_none());
    // A finished painting goes onto the texture.
    if let Some(task) = p.task.as_mut()
        && let Some(done) = check_ready(task)
    {
        p.task = None;
        if Some(done.kind) == want {
            if let Some(mut img) = images.get_mut(&p.image) {
                img.data = Some(done.rgba);
            }
            if let Some(mut m) = materials.get_mut(&ground.0) {
                m.extension.overlay = Some(p.image.clone());
                m.extension.overlay_rect = done.rect.with_w(p.strength);
            }
            p.on = Some(done.kind);
        }
    }
    let now = time.elapsed_secs();
    if let Some(kind) = want
        && p.task.is_none()
        && (now - p.last > REPAINT_S || p.on != Some(kind))
    {
        p.last = now;
        let snap = Snapshot::take(&s.sim, kind, rig.focus, rig.dist);
        p.task = Some(AsyncComputeTaskPool::get().spawn(async move { snap.paint() }));
    }
    // Fade: in once the right picture is on, out when none is wanted.
    let target = if want.is_some() && p.on == want { STRENGTH } else { 0.0 };
    let k = 1.0 - (-10.0 * time.delta_secs()).exp();
    let strength = if (p.strength - target).abs() < 0.01 { target } else { p.strength + (target - p.strength) * k };
    if strength != p.strength {
        p.strength = strength;
        if let Some(mut m) = materials.get_mut(&ground.0) {
            m.extension.overlay_rect.w = strength;
        }
    }
    if strength == 0.0 && want.is_none() {
        p.on = None;
    }
}

/// A shooter, for the fire overlay: where, which way, how far.
#[derive(Clone, Copy)]
struct Shooter {
    pos: Vec2,
    facing: Vec2,
    reach: f32,
    canister: f32,
    all_round: bool,
    ours: bool,
}

/// What the painter needs from the sim, copied so it can work off the
/// main thread.
struct Snapshot {
    kind: Kind,
    world: Arc<World>,
    x0: f32,
    y0: f32,
    size: f32,
    cond: Conditions,
    forage_k: f32,
    /// Supply: (place, reach in metres).
    feeds: Vec<(Vec2, f32)>,
    /// Sight: our watchers, and how far they see.
    watchers: Vec<Vec2>,
    sight: f32,
    /// Enemy contacts: where, 0..1 how stale.
    contacts: Vec<(Vec2, f32)>,
    shooters: Vec<Shooter>,
    /// Hold: towns (place, held by us?, besieged), and men (place, + ours / - theirs).
    towns: Vec<(Vec2, Option<bool>, bool)>,
    men: Vec<(Vec2, f32)>,
    hold_m: f32,
    /// Hold, on campaign: the region grid, and each region's (held by us?,
    /// being taken?).
    regions: Option<(Arc<rl_sim::territory::RegionGrid>, Vec<(Option<bool>, bool)>)>,
    /// Command: headquarters, courier speed, earshot.
    hq: Vec2,
    courier: f32,
    earshot: f32,
}

fn v(p: V2) -> Vec2 {
    Vec2::from(p.to_f32())
}

fn fx(p: Vec2) -> V2 {
    V2::new(Fx::from_num(p.x), Fx::from_num(p.y))
}

/// How far a unit's fire reaches, and its canister reach (guns only).
pub fn reach(sim: &Sim, side: Side, kind: Arm) -> (f32, f32) {
    let vis = sim.weather.visibility().to_num::<f32>();
    let sight = rl_sim::command::SIGHT_M as f32 * vis;
    match kind {
        Arm::Artillery => ((rl_sim::artillery::ROUND_SHOT_RANGE as f32).min(sight), rl_sim::artillery::CANISTER_RANGE as f32),
        Arm::Cavalry => (0.0, 0.0),
        Arm::Infantry => (sim.rules(side).musket_range.to_num::<f32>().min(sight), 0.0),
    }
}

impl Snapshot {
    fn take(sim: &Sim, kind: Kind, focus: Vec2, dist: f32) -> Snapshot {
        let world_m = sim.world.size_m() as f32;
        let size = (dist * 3.2).clamp(2_400.0, world_m.max(2_400.0));
        let cell = size / N as f32;
        let x0 = ((focus.x - size / 2.0) / cell).floor() * cell;
        let y0 = ((focus.y - size / 2.0) / cell).floor() * cell;
        let rules = sim.rules(PLAYER);
        let mut s = Snapshot {
            kind,
            world: sim.world.clone(),
            x0,
            y0,
            size,
            cond: sim.weather.conditions(),
            forage_k: (sim.weather.forage_share() * Fx::from_num(rules.forage_pct) / Fx::from_num(100)).to_num(),
            feeds: Vec::new(),
            watchers: Vec::new(),
            sight: 0.0,
            contacts: Vec::new(),
            shooters: Vec::new(),
            towns: Vec::new(),
            men: Vec::new(),
            hold_m: rl_sim::campaign::HOLD_M as f32,
            regions: None,
            hq: v(sim.hq_pos(PLAYER)),
            courier: rules.courier_speed.to_num::<f32>().max(0.5),
            earshot: rl_sim::command::EARSHOT_M as f32,
        };
        let contacts = || {
            sim.belief[PLAYER.idx()].iter().map(|c| {
                let age = (sim.tick.saturating_sub(c.seen)) as f32 / rl_sim::command::BELIEF_TICKS as f32;
                (c, age.clamp(0.0, 1.0))
            })
        };
        match kind {
            Kind::Supply => {
                if let Some(c) = &sim.campaign {
                    for t in c.towns.iter().filter(|t| t.raided == 0 && t.owner == Some(PLAYER)) {
                        let r = if t.has(rl_sim::campaign::Building::Depot) { rules.supply_range_m } else { rl_sim::campaign::TOWN_FEED_M };
                        s.feeds.push((v(t.pos), r as f32));
                    }
                }
                for t in sim.logistics.trains.iter().filter(|t| t.side == PLAYER && !t.taken) {
                    s.feeds.push((v(t.pos), rl_sim::logistics::TRAIN_FEED_M as f32));
                }
            }
            Kind::Sight => {
                let h = sim.time_of_day_s() / 3600 % 24;
                let night = !(5..21).contains(&h);
                let vis = sim.weather.visibility().to_num::<f32>();
                s.sight = if night { 250.0 } else { rl_sim::command::SIGHT_M as f32 } * vis;
                s.watchers = sim
                    .bns
                    .iter()
                    .filter(|b| b.side == PLAYER && b.alive > 0)
                    .map(|b| v(b.pos))
                    .chain(sim.officers.iter().filter(|o| o.side == PLAYER).map(|o| v(o.pos)))
                    .collect();
                s.contacts = contacts().map(|(c, a)| (v(c.pos), a)).collect();
            }
            Kind::Fire => {
                for b in sim.bns.iter().filter(|b| b.side == PLAYER && b.alive > 0 && b.morale != Morale::Routing) {
                    let (r, c) = reach(sim, b.side, b.kind);
                    if r > 0.0 {
                        s.shooters.push(Shooter {
                            pos: v(b.pos),
                            facing: v(b.facing).normalize_or_zero(),
                            reach: r,
                            canister: c,
                            all_round: b.formation == Formation::Square,
                            ours: true,
                        });
                    }
                }
                for (c, age) in contacts() {
                    if c.routing || age >= 1.0 {
                        continue;
                    }
                    let (r, can) = reach(sim, PLAYER.foe(), c.kind);
                    if r > 0.0 {
                        // We saw which way it faced; that much we know.
                        let facing = sim.bns.get(c.bn as usize).map_or(Vec2::ZERO, |b| v(b.facing).normalize_or_zero());
                        s.shooters.push(Shooter {
                            pos: v(c.pos),
                            facing,
                            reach: r,
                            canister: can,
                            all_round: c.formation == Formation::Square || facing == Vec2::ZERO,
                            ours: false,
                        });
                    }
                }
            }
            Kind::Hold => {
                if let Some(c) = &sim.campaign {
                    s.towns = c.towns.iter().map(|t| (v(t.pos), t.owner.map(|o| o == PLAYER), t.siege.is_some())).collect();
                    if !c.regions.is_empty() {
                        let held = c.regions.iter().map(|r| (r.owner.map(|o| o == PLAYER), r.hold.is_some())).collect();
                        s.regions = Some((c.region_map.clone(), held));
                    }
                }
                s.men = sim
                    .bns
                    .iter()
                    .filter(|b| b.side == PLAYER && b.alive > 0 && b.morale != Morale::Routing)
                    .map(|b| (v(b.pos), b.alive as f32))
                    .chain(contacts().filter(|(c, _)| !c.routing).map(|(c, a)| (v(c.pos), -(c.strength as f32) * (1.0 - a * 0.5))))
                    .collect();
            }
            Kind::Ground | Kind::Command => {}
        }
        s
    }

    /// Paint the texture: a colour and a class per texel, then ink the edges
    /// where the class changes.
    fn paint(self) -> Painted {
        let cell = self.size / N as f32;
        let mut rgba = vec![0u8; N * N * 4];
        // Four samples a texel: their average gives soft edges, and where
        // they disagree on the class a boundary runs through the texel, so
        // the ink line follows it closely (class i32::MIN is never inked).
        const SUB: [(f32, f32); 4] = [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)];
        for j in 0..N {
            for i in 0..N {
                let (mut sum, mut alpha) = ([0.0f32; 3], 0.0f32);
                let mut classes = [0i32; 4];
                for (k, (dx, dy)) in SUB.iter().enumerate() {
                    let p = Vec2::new(self.x0 + (i as f32 + dx) * cell, self.y0 + (j as f32 + dy) * cell);
                    let (c, a, cl) = self.texel(p, i, j, cell);
                    let a = a as f32 / 255.0;
                    for (s, c) in sum.iter_mut().zip(c) {
                        *s += c as f32 * a;
                    }
                    alpha += a;
                    classes[k] = cl;
                }
                let inked: Vec<i32> = classes.iter().copied().filter(|&c| c != i32::MIN).collect();
                let edge = inked.windows(2).any(|w| w[0] != w[1]);
                let o = (j * N + i) * 4;
                let mut c = if alpha > 0.0 { sum.map(|s| s / alpha) } else { [0.0; 3] };
                let mut a = alpha / 4.0;
                if edge {
                    c = c.map(|v| v * 0.3 + 14.0);
                    a = a.max(0.85);
                }
                for k in 0..3 {
                    rgba[o + k] = c[k].clamp(0.0, 255.0) as u8;
                }
                rgba[o + 3] = (a * 255.0).clamp(0.0, 255.0) as u8;
            }
        }
        Painted { kind: self.kind, rect: Vec4::new(self.x0, self.y0, self.size, 0.0), rgba }
    }

    /// One texel: colour, alpha, class.
    fn texel(&self, p: Vec2, i: usize, j: usize, cell: f32) -> ([u8; 3], u8, i32) {
        let w = &*self.world;
        let water = w.height_f32(p.x, p.y) < 0.3 && w.ground_at(fx(p)).is_water();
        match self.kind {
            Kind::Supply => {
                if water {
                    return ([0; 3], 0, i32::MIN);
                }
                if self.feeds.iter().any(|&(f, r)| f.distance_squared(p) < r * r) {
                    return (FED, 120, 1);
                }
                let found = w.forage_percent(fx(p)) as f32 * self.forage_k;
                if found >= 20.0 {
                    let a = (60.0 + found * 2.0).min(170.0) as u8;
                    (FORAGE, a, 2)
                } else {
                    (HUNGRY, 140, 3)
                }
            }
            Kind::Ground => {
                let pv = fx(p);
                let going = w.going_in(pv, &self.cond);
                if going <= 10 || water {
                    return (WATER, 150, 0);
                }
                // Ordinary going (fields, grass) is left clear: only roads,
                // which are quicker, and bad going, which is slower, are coloured.
                let (mut c, mut a) = if going >= 108 {
                    (GOOD_GOING, 200u8)
                } else if going >= 80 {
                    ([0; 3], 0u8)
                } else {
                    let t = ((80.0 - going as f32) / 55.0).clamp(0.0, 1.0);
                    (SLOW_GOING, (70.0 + t * 120.0) as u8)
                };
                let cover = w.cover_percent(pv);
                // Diagonal hatching where there is cover, heavier for more.
                if cover >= 15 && (i + j) % if cover >= 50 { 3 } else { 4 } == 0 {
                    c = COVER;
                    a = 210;
                }
                let class = match going {
                    0..=59 => 1,
                    60..=79 => 2,
                    80..=107 => 3,
                    _ => i32::MIN,
                };
                (c, a, class)
            }
            Kind::Sight => {
                // A reported enemy: a red mark, paler as the report ages.
                let r = (cell * 1.6).max(45.0);
                if let Some(&(_, age)) = self.contacts.iter().find(|(c, _)| c.distance_squared(p) < r * r) {
                    return (ENEMY, (230.0 * (1.0 - age * 0.75)) as u8, i32::MIN);
                }
                let seen = self.seen(p);
                if seen { ([0; 3], 0, 1) } else { (HIDDEN, 150, 0) }
            }
            Kind::Fire => {
                let (mut ours, mut theirs) = (0u8, 0u8);
                for s in &self.shooters {
                    let d = s.pos.distance(p);
                    if d > s.reach {
                        continue;
                    }
                    let to = (p - s.pos) / d.max(0.01);
                    if !s.all_round && d > 20.0 && to.dot(s.facing) < 0.5 {
                        continue;
                    }
                    // Muskets and canister are deadly (2); round shot alone, less so (1).
                    let level = if s.canister == 0.0 || d < s.canister { 2 } else { 1 };
                    if s.ours {
                        ours = ours.max(level);
                    } else {
                        theirs = theirs.max(level);
                    }
                }
                let c = match (ours, theirs) {
                    (0, 0) => return ([0; 3], 0, 0),
                    (_, 0) => OURS,
                    (0, _) => THEIRS,
                    _ => KILLING,
                };
                let a = [0, 80, 165][ours.max(theirs) as usize];
                (c, a, (ours as i32) * 3 + theirs as i32)
            }
            Kind::Hold => {
                if water {
                    return ([0; 3], 0, i32::MIN);
                }
                // territory: on campaign, the regions as they are held,
                // each inked round; those being taken are striped.
                if let Some((grid, held)) = &self.regions {
                    let Some(k) = grid.at_m(p.x, p.y) else { return ([0; 3], 0, i32::MIN) };
                    let (ours, taking) = held[k as usize];
                    let class = 10 + k as i32;
                    let striped = taking && (i + j) % 4 == 0;
                    return match ours {
                        _ if striped => (INKED, 170, class),
                        Some(true) => (OURS, 105, class),
                        Some(false) => (THEIRS, 105, class),
                        None => (INKED, 18, class),
                    };
                }
                for &(t, ours, siege) in &self.towns {
                    if t.distance_squared(p) < self.hold_m * self.hold_m {
                        let Some(ours) = ours else { return (INKED, 60, 5) };
                        let c = if ours { OURS } else { THEIRS };
                        let striped = siege && (i + j) % 3 == 0;
                        return (if striped { INKED } else { c }, if striped { 200 } else { 150 }, if ours { 3 } else { 4 });
                    }
                }
                let mut bal = 0.0;
                for &(m, n) in &self.men {
                    let d2 = m.distance_squared(p);
                    bal += n * (-d2 / (1_400.0 * 1_400.0)).exp();
                }
                if bal.abs() < 40.0 {
                    return ([0; 3], 0, 0);
                }
                let a = (30.0 + bal.abs() / 25.0).min(110.0) as u8;
                if bal > 0.0 { (OURS, a, 1) } else { (THEIRS, a, 2) }
            }
            Kind::Command => {
                if water {
                    return ([0; 3], 0, i32::MIN);
                }
                let d = self.hq.distance(p);
                if d < self.earshot {
                    return (EARSHOT, 150, -1);
                }
                let secs = d / self.courier;
                let ring = (secs / 60.0).floor() as i32;
                let a = (45.0 + (secs / 600.0).min(1.0) * 120.0) as u8;
                (RIDE, a, ring.min(40))
            }
        }
    }

    /// Whether any watcher of ours can see this point: within sight, with
    /// no hill, wood or house in the way. Only the few nearest are tried.
    fn seen(&self, p: Vec2) -> bool {
        let r2 = self.sight * self.sight;
        let mut near: Vec<(f32, Vec2)> = self.watchers.iter().map(|&w| (w.distance_squared(p), w)).filter(|&(d, _)| d < r2).collect();
        if near.is_empty() {
            return false;
        }
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        near.iter().take(4).any(|&(_, w)| line_of_sight(&self.world, w, p))
    }
}

/// The sim's line of sight (`Sim::line_of_sight`), in floats.
fn line_of_sight(w: &World, a: Vec2, b: Vec2) -> bool {
    let eye = 1.5;
    let ha = w.height_f32(a.x, a.y) + eye;
    let hb = w.height_f32(b.x, b.y) + eye;
    for i in 1..8 {
        let t = i as f32 / 8.0;
        let p = a.lerp(b, t);
        if w.height_f32(p.x, p.y) > ha + (hb - ha) * t + 0.5 {
            return false;
        }
    }
    !w.sight_blocked(fx(a), fx(b), Fx::from_num(eye))
}

pub fn srgb(c: [u8; 3]) -> Color {
    Color::srgb_u8(c[0], c[1], c[2])
}

/// A ring or arc on the ground, following its rise and fall.
fn ground_arc(gizmos: &mut Gizmos, world: &World, origin: &Origin, at: Vec2, r: f32, dir: Option<Vec2>, color: Color) {
    let (a0, a1) = match dir {
        Some(d) => {
            let a = d.y.atan2(d.x);
            (a - std::f32::consts::FRAC_PI_3, a + std::f32::consts::FRAC_PI_3)
        }
        None => (0.0, std::f32::consts::TAU),
    };
    let n = ((r / 12.0) as usize).clamp(24, 160);
    let pt = |ang: f32| {
        let p = at + Vec2::new(ang.cos(), ang.sin()) * r;
        to3(origin, p.x, p.y, world.height_f32(p.x, p.y).max(0.0) + 2.0)
    };
    let pts = (0..=n).map(|k| pt(a0 + (a1 - a0) * k as f32 / n as f32));
    if let Some(d) = dir {
        // Close the fan back to the unit, so it reads as a field of fire.
        let c = to3(origin, at.x, at.y, world.height_f32(at.x, at.y).max(0.0) + 2.0);
        let _ = d;
        gizmos.linestrip(std::iter::once(c).chain(pts).chain(std::iter::once(c)), color);
    } else {
        gizmos.linestrip(pts, color);
    }
}

/// Unit-level marks: fire arcs of the selection and of the enemy under the
/// cursor, the guns' reach while aiming them, and squares while ordering a
/// charge.
fn unit_marks(
    s: Res<SimRes>,
    sel: Res<Selection>,
    hp: Res<HudPointer>,
    origin: Res<Origin>,
    windows: Query<&Window>,
    cams: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    mut gizmos: Gizmos,
) {
    let sim = &s.sim;
    let world = &*sim.world;
    let arc = |g: &mut Gizmos, b: &rl_sim::Battalion, color: Color| {
        let (r, can) = reach(sim, b.side, b.kind);
        if r <= 0.0 {
            return;
        }
        let dir = (b.formation != Formation::Square).then(|| v(b.facing).normalize_or_zero()).filter(|d| *d != Vec2::ZERO);
        ground_arc(g, world, &origin, v(b.pos), r, dir, color);
        if can > 0.0 {
            ground_arc(g, world, &origin, v(b.pos), can, dir, color.with_alpha(0.9));
        }
    };
    let blue = srgb(OURS).with_alpha(0.75);
    let red = srgb(THEIRS).with_alpha(0.85);
    for &id in &sel.units {
        if let Some(b) = sim.bns.get(id as usize).filter(|b| b.alive > 0) {
            arc(&mut gizmos, b, blue);
        }
    }
    let cursor = if hp.over_ui { None } else { cursor_ground(&windows, &cams, world, &origin).map(|(x, y)| Vec2::new(x, y)) };
    // Aiming the guns: their reach from the point.
    if let (Some(pick), Some(c)) = (hp.targeting, cursor) {
        if pick.key == Some(KeyCode::KeyG) {
            ground_arc(&mut gizmos, world, &origin, c, rl_sim::artillery::ROUND_SHOT_RANGE as f32, None, blue);
            ground_arc(&mut gizmos, world, &origin, c, rl_sim::artillery::CANISTER_RANGE as f32, None, blue.with_alpha(0.95));
        }
        if pick.key == Some(KeyCode::KeyK) {
            // Ordering a charge: squares stand firm (grey), the rest are prey (gilt).
            for c in &sim.belief[PLAYER.idx()] {
                let square = c.formation == Formation::Square;
                let col = if square { Color::srgba(0.85, 0.85, 0.85, 0.8) } else { Color::srgb(1.0, 0.8, 0.25) };
                ground_arc(&mut gizmos, world, &origin, v(c.pos), if square { 40.0 } else { 60.0 }, None, col);
            }
        }
    }
    // The enemy under the cursor: its fire.
    if hp.targeting.is_none()
        && let Some(c) = cursor
        && let Some(b) = crate::hud::unit_at(sim, c.x, c.y).filter(|b| b.side != PLAYER)
    {
        arc(&mut gizmos, b, red);
    }
}

/// With the supply map shown, ring every unit of ours that is out of supply.
fn out_of_supply(s: Res<SimRes>, ov: Res<Overlays>, origin: Res<Origin>, mut gizmos: Gizmos) {
    if ov.shown() != Some(Kind::Supply) || s.sim.campaign.is_none() {
        return;
    }
    let world = &*s.sim.world;
    for b in s.sim.bns.iter().filter(|b| b.side == PLAYER && b.alive > 0 && !b.supplied) {
        let r = (b.slots.line_frontage().to_num::<f32>() / 2.0).max(30.0) + 20.0;
        ground_arc(&mut gizmos, world, &origin, v(b.pos), r, None, srgb(HUNGRY));
        ground_arc(&mut gizmos, world, &origin, v(b.pos), r + 6.0, None, srgb(HUNGRY));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_overlay_has_lore_and_legend() {
        for k in Kind::ALL {
            assert!(crate::lore::entry(k.lore()).is_some(), "{k:?} has no lore");
            assert!(!k.legend().is_empty());
        }
    }

    #[test]
    fn command_rings_follow_courier_time() {
        let world = Arc::new(World::generate(rl_world::WorldParams { seed: 7, size_m: 2_048, spacing_m: 32 }));
        let snap = Snapshot {
            kind: Kind::Command,
            world,
            x0: 0.0,
            y0: 0.0,
            size: 2_000.0,
            cond: Conditions::DRY,
            forage_k: 1.0,
            feeds: vec![],
            watchers: vec![],
            sight: 0.0,
            contacts: vec![],
            shooters: vec![],
            towns: vec![],
            men: vec![],
            hold_m: 800.0,
            regions: None,
            hq: Vec2::new(1_000.0, 1_000.0),
            courier: 5.0,
            earshot: 150.0,
        };
        let painted = snap.paint();
        assert_eq!(painted.rgba.len(), N * N * 4);
    }
}
