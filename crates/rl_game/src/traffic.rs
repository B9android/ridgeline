//! graphics: traffic on the roads. Every way on the island carries what its
//! kind would: walkers on the trails and paths, farm carts on the tracks and
//! lanes, wagons, riders and files of soldiers on the roads and the grand
//! highway, a crowd in the cobbled streets. They keep to the right, so
//! traffic passes, and follow the road round its bends.
//!
//! Like `life`, everything is placed once from the world and moves on the
//! clock alone (along a stretch of road, a pause, and back), so it costs no
//! state and never touches the sim. Only what is near the camera is drawn,
//! in the figures band, clear of the fighting; by night only the riders.

use crate::{
    AppState, GameSet, Origin,
    camera::CamRig,
    input::PLAYER,
    meshes::{self, MeshBuilder, Uniform, rgb},
    sim_bridge::SimRes,
    sky::Daylight,
    units::{FigureMaterial, Gait, Hidable, TAG_EASE, TAG_FOLK, TAG_MOVING, TAG_QUAD, TAG_STILL},
};
use bevy::{mesh::MeshTag, prelude::*};
use rl_sim::Side;
use rl_world::{Way, WayKind, World};

pub struct TrafficPlugin;

impl Plugin for TrafficPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(AppState::Battle), setup).add_systems(Update, (pick, travel).chain().in_set(GameSet::Present));
    }
}

/// Figures, beasts and vehicles drawn at once, at most.
const POOL: usize = 520;
/// Drawn within this distance of the camera's focus, metres.
const NEAR_M: f32 = 700.0;
/// Nothing on the roads within this distance of a battalion, metres.
const CLEAR_M: f32 = 220.0;
/// How much of `WayKind::traffic_per_km` is on the road at once.
const DENSITY: f32 = 1.2;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// A man or woman on foot.
    Walker,
    /// A farm cart: one horse, two wheels, a carter on the board.
    Cart,
    /// A covered wagon behind a pair.
    Wagon,
    /// A courier or a trooper on his own.
    Rider,
    /// A file of soldiers marching in twos, an officer at the head.
    Squad,
}

impl Kind {
    /// Pace, m/s, and the pause at each end, s.
    fn pace(self) -> (f32, f32) {
        match self {
            Kind::Walker => (1.3, 20.0),
            Kind::Cart => (1.4, 40.0),
            Kind::Wagon => (1.2, 60.0),
            Kind::Rider => (3.6, 15.0),
            Kind::Squad => (1.4, 50.0),
        }
    }
    /// Its length along the road, m, so the ends of a stretch fit it.
    fn length(self) -> f32 {
        match self {
            Kind::Walker => 1.0,
            Kind::Cart => 5.0,
            Kind::Wagon => 7.0,
            Kind::Rider => 2.5,
            Kind::Squad => 9.0,
        }
    }
}

/// A road as a polyline with the distance along it at each point.
#[derive(Clone, Debug)]
pub struct Path {
    pts: Vec<Vec2>,
    cum: Vec<f32>,
    pub kind: WayKind,
}

impl Path {
    pub fn new(w: &Way) -> Self {
        let pts: Vec<Vec2> = w.pts.iter().map(|p| Vec2::from(p.to_f32())).collect();
        let mut cum = Vec::with_capacity(pts.len());
        let mut d = 0.0;
        for (i, p) in pts.iter().enumerate() {
            if i > 0 {
                d += p.distance(pts[i - 1]);
            }
            cum.push(d);
        }
        Self { pts, cum, kind: w.kind }
    }
    pub fn len(&self) -> f32 {
        self.cum.last().copied().unwrap_or(0.0)
    }
    /// The point `s` metres along, and the way the road runs there.
    pub fn at(&self, s: f32) -> (Vec2, Vec2) {
        let n = self.pts.len();
        if n < 2 {
            return (self.pts.first().copied().unwrap_or(Vec2::ZERO), Vec2::X);
        }
        let s = s.clamp(0.0, self.len());
        let i = self.cum.partition_point(|&c| c <= s).clamp(1, n - 1);
        let (a, b) = (self.pts[i - 1], self.pts[i]);
        let seg = (self.cum[i] - self.cum[i - 1]).max(1e-4);
        let k = ((s - self.cum[i - 1]) / seg).clamp(0.0, 1.0);
        (a.lerp(b, k), (b - a).normalize_or(Vec2::X))
    }
}

/// One journey: from `s0` to `s1` along a road, a pause, and back.
#[derive(Clone, Copy, Debug)]
pub struct Trip {
    pub way: u32,
    pub kind: Kind,
    pub s0: f32,
    pub s1: f32,
    pub phase: f32,
    pub look: u8,
}

impl Trip {
    /// How far along the road the head of it is at time `t` (s), which way
    /// it travels (+1 toward `s1`), and whether it is moving.
    pub fn at(&self, t: f32) -> (f32, f32, bool) {
        let (pace, rest) = self.kind.pace();
        let d = (self.s1 - self.s0).abs().max(0.01);
        let go = d / pace;
        let cycle = 2.0 * (go + rest);
        let k = (t / cycle + self.phase).fract() * cycle;
        if k < go {
            (self.s0 + pace * k, 1.0, true)
        } else if k < go + rest {
            (self.s1, 1.0, false)
        } else if k < 2.0 * go + rest {
            (self.s1 - pace * (k - go - rest), -1.0, true)
        } else {
            (self.s0, -1.0, false)
        }
    }
}

fn hash(i: u32, k: u32) -> f32 {
    let mut x = i.wrapping_mul(0x9E37_79B9) ^ k.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    (x & 0xFFFF) as f32 / 65536.0
}

/// Everyone on the roads of the island, placed once from the world.
pub fn plan(world: &World) -> (Vec<Path>, Vec<Trip>) {
    let paths: Vec<Path> = world.ways.iter().map(Path::new).collect();
    let mut trips = Vec::new();
    let seed = world.params.seed as u32;
    for (wi, p) in paths.iter().enumerate() {
        let len = p.len();
        if len < 30.0 {
            continue;
        }
        let (walkers, carts) = p.kind.traffic_per_km();
        let km = len / 1000.0;
        let n_walk = walkers * km * DENSITY;
        let n_cart = carts * km * DENSITY;
        // Fractions round up by chance, so short lanes still see someone.
        let count = |n: f32, k: u32| n.floor() as u32 + u32::from(hash(seed ^ wi as u32, k) < n.fract());
        let mut add = |kind: Kind, j: u32| {
            let h = |k: u32| hash(seed ^ (wi as u32).wrapping_mul(977) ^ j.wrapping_mul(131), k);
            let span = (120.0 + h(1) * 480.0).min(len - kind.length() - 2.0);
            if span < 20.0 {
                return;
            }
            let s0 = kind.length() + h(2) * (len - span - kind.length());
            let (s0, s1) = if h(3) < 0.5 { (s0, s0 + span) } else { (s0 + span, s0) };
            trips.push(Trip { way: wi as u32, kind, s0, s1, phase: h(4), look: (h(5) * 8.0) as u8 });
        };
        for j in 0..count(n_walk, 11) {
            add(Kind::Walker, j);
        }
        for j in 0..count(n_cart, 12) {
            let r = hash(seed ^ wi as u32, 100 + j);
            let kind = match p.kind {
                WayKind::Track | WayKind::Lane | WayKind::Street => Kind::Cart,
                WayKind::Road => [Kind::Cart, Kind::Cart, Kind::Wagon, Kind::Rider][(r * 4.0) as usize],
                WayKind::Paved | WayKind::Highway => [Kind::Wagon, Kind::Wagon, Kind::Cart, Kind::Rider, Kind::Squad][(r * 5.0) as usize],
                _ => continue,
            };
            add(kind, 1000 + j);
        }
    }
    (paths, trips)
}

// ---------------------------------------------------------------- meshes

/// A draught horse in harness, on the frame the gait in `figure.wesl` fits.
fn draught_horse(coat: [f32; 4]) -> Mesh {
    let mut m = MeshBuilder::default();
    let t = Transform::IDENTITY;
    let black = rgb(20, 18, 16);
    let leather = rgb(60, 40, 26);
    for (x, z) in [(-0.19, -0.65), (0.19, -0.65), (-0.19, 0.6), (0.19, 0.6)] {
        m.cuboid(&t, Vec3::new(x, 0.42, z), Vec3::new(0.07, 0.42, 0.08), coat);
        m.cuboid(&t, Vec3::new(x, 0.06, z), Vec3::new(0.085, 0.06, 0.09), rgb(220, 214, 200)); // feathered feet
    }
    m.cuboid(&t, Vec3::new(0.0, 1.12, 0.0), Vec3::new(0.3, 0.3, 0.86), coat);
    let neck = Transform::from_xyz(0.0, 1.45, -0.82).with_rotation(Quat::from_rotation_x(0.8));
    m.cuboid(&neck, Vec3::ZERO, Vec3::new(0.15, 0.36, 0.19), coat);
    m.cuboid(&t, Vec3::new(0.0, 1.66, -1.12), Vec3::new(0.12, 0.13, 0.28), coat);
    m.cuboid(&t, Vec3::new(0.0, 1.1, 0.94), Vec3::new(0.06, 0.3, 0.06), black);
    // Collar and traces.
    m.cuboid(&neck, Vec3::new(0.0, -0.15, 0.0), Vec3::new(0.2, 0.08, 0.23), leather);
    for x in [-0.31f32, 0.31] {
        m.cuboid(&t, Vec3::new(x, 1.08, 0.3), Vec3::new(0.015, 0.02, 0.9), leather);
    }
    m.build()
}

fn wheel(m: &mut MeshBuilder, at: Vec3, r: f32, color: [f32; 4]) {
    // A rim of eight staves and a hub, standing in the YZ plane.
    for k in 0..8 {
        let a = k as f32 / 8.0 * std::f32::consts::TAU;
        let c = at + Vec3::new(0.0, a.sin() * r, a.cos() * r);
        let tr = Transform::from_translation(c).with_rotation(Quat::from_rotation_x(-a));
        m.cuboid(&tr, Vec3::ZERO, Vec3::new(0.03, 0.04, r * 0.42), color);
    }
    m.cuboid(&Transform::from_translation(at), Vec3::ZERO, Vec3::new(0.05, 0.07, 0.07), color);
}

/// A two-wheeled farm cart, shafts forward (-Z), with a carter on the board
/// and a load of sacks or hay. Its origin is where the shafts meet the horse.
fn cart(load: u8) -> Mesh {
    let mut m = MeshBuilder::default();
    let t = Transform::IDENTITY;
    let wood = rgb(120, 86, 52);
    let dark = rgb(70, 50, 32);
    // Shafts from the horse back to the bed.
    for x in [-0.36f32, 0.36] {
        m.cuboid(&t, Vec3::new(x, 0.95, 0.9), Vec3::new(0.03, 0.03, 1.1), wood);
    }
    // Bed, sides, wheels.
    m.cuboid(&t, Vec3::new(0.0, 0.85, 2.7), Vec3::new(0.6, 0.05, 0.9), wood);
    for x in [-0.6f32, 0.6] {
        m.cuboid(&t, Vec3::new(x, 1.05, 2.7), Vec3::new(0.03, 0.2, 0.9), wood);
        wheel(&mut m, Vec3::new(x * 1.12, 0.62, 2.8), 0.6, dark);
    }
    m.cuboid(&t, Vec3::new(0.0, 1.05, 3.58), Vec3::new(0.6, 0.2, 0.03), wood);
    match load % 3 {
        0 => {
            // Hay, heaped.
            m.blob(Vec3::new(0.0, 1.3, 2.8), Vec3::new(0.62, 0.45, 0.85), 0.0, rgb(206, 182, 108));
        }
        1 => {
            // Sacks.
            for (x, z) in [(-0.3, 2.3), (0.3, 2.4), (-0.25, 3.0), (0.28, 3.05), (0.0, 2.7)] {
                m.blob(Vec3::new(x, 1.12, z), Vec3::new(0.24, 0.18, 0.3), 0.0, rgb(196, 180, 146));
            }
        }
        _ => {
            // Barrels.
            for (x, z) in [(-0.3, 2.3), (0.3, 2.3), (-0.3, 3.1), (0.3, 3.1)] {
                m.cuboid(&t, Vec3::new(x, 1.15, z), Vec3::new(0.22, 0.28, 0.22), rgb(110, 76, 44));
            }
        }
    }
    // The carter on the front board, reins in hand.
    let coat = [rgb(96, 70, 48), rgb(58, 62, 70), rgb(110, 40, 36)][(load % 3) as usize];
    m.cuboid(&t, Vec3::new(0.0, 0.9, 1.75), Vec3::new(0.5, 0.04, 0.12), wood);
    for x in [-0.09f32, 0.09] {
        m.cuboid(&t, Vec3::new(x, 0.98, 1.6), Vec3::new(0.07, 0.07, 0.2), rgb(150, 130, 100));
        m.cuboid(&t, Vec3::new(x, 0.72, 1.42), Vec3::new(0.065, 0.24, 0.07), rgb(30, 26, 22));
    }
    m.cuboid(&t, Vec3::new(0.0, 1.32, 1.78), Vec3::new(0.2, 0.32, 0.12), coat);
    let arm = |x: f32| Transform::from_xyz(x, 1.3, 1.55).with_rotation(Quat::from_rotation_x(1.0));
    m.cuboid(&arm(-0.2), Vec3::ZERO, Vec3::new(0.05, 0.2, 0.055), coat);
    m.cuboid(&arm(0.2), Vec3::ZERO, Vec3::new(0.05, 0.2, 0.055), coat);
    m.cuboid(&t, Vec3::new(0.0, 1.74, 1.78), Vec3::new(0.1, 0.11, 0.1), rgb(222, 178, 150));
    m.cuboid(&t, Vec3::new(0.0, 1.86, 1.78), Vec3::new(0.17, 0.015, 0.17), rgb(30, 26, 22));
    m.cuboid(&t, Vec3::new(0.0, 1.93, 1.78), Vec3::new(0.1, 0.07, 0.1), rgb(30, 26, 22));
    m.build()
}

/// A four-wheeled wagon under a canvas tilt, pole forward for a pair. Origin
/// between the horses' haunches.
fn wagon(army: bool) -> Mesh {
    let mut m = MeshBuilder::default();
    let t = Transform::IDENTITY;
    let wood = if army { rgb(78, 86, 62) } else { rgb(120, 86, 52) };
    let dark = rgb(50, 40, 30);
    let canvas = rgb(226, 218, 196);
    m.cuboid(&t, Vec3::new(0.0, 0.9, 0.6), Vec3::new(0.03, 0.03, 0.9), wood);
    m.cuboid(&t, Vec3::new(0.0, 1.0, 3.2), Vec3::new(0.75, 0.06, 1.7), wood);
    for x in [-0.75f32, 0.75] {
        m.cuboid(&t, Vec3::new(x, 1.25, 3.2), Vec3::new(0.03, 0.25, 1.7), wood);
        for z in [2.0f32, 4.4] {
            wheel(&mut m, Vec3::new(x * 1.08, 0.66, z), if z > 3.0 { 0.66 } else { 0.5 }, dark);
        }
    }
    // The tilt: hoops under canvas, a little higher at the ends.
    let n = 6;
    for k in 0..n {
        let a0 = k as f32 / n as f32 * std::f32::consts::PI;
        let a1 = (k + 1) as f32 / n as f32 * std::f32::consts::PI;
        let p = |a: f32, z: f32| Vec3::new(a.cos() * 0.78, 1.5 + a.sin() * 0.8 + (z - 3.2).abs() * 0.08, z);
        m.quad(p(a0, 1.5), p(a1, 1.5), p(a1, 4.9), p(a0, 4.9), canvas);
    }
    // The driver on the box.
    m.cuboid(&t, Vec3::new(0.0, 1.55, 1.6), Vec3::new(0.2, 0.32, 0.12), if army { rgb(70, 76, 90) } else { rgb(58, 62, 70) });
    m.cuboid(&t, Vec3::new(0.0, 1.97, 1.6), Vec3::new(0.1, 0.11, 0.1), rgb(222, 178, 150));
    m.cuboid(&t, Vec3::new(0.0, 2.1, 1.6), Vec3::new(0.16, 0.05, 0.16), rgb(30, 26, 22));
    m.build()
}

// ---------------------------------------------------------------- drawing

#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    Man(u8),
    Woman(u8),
    Horse(u8),
    Cart(u8),
    Wagon(bool),
    Rider(bool),
    Soldier,
    Officer,
}

#[derive(Resource)]
struct Roads {
    paths: Vec<Path>,
    trips: Vec<Trip>,
    shown: Vec<usize>,
    kit: Vec<(Part, Handle<Mesh>)>,
    replan: f32,
}

#[derive(Component)]
struct Slot(usize);

fn setup(mut commands: Commands, sim: Res<SimRes>, mut meshes: ResMut<Assets<Mesh>>, mut figs: ResMut<Assets<FigureMaterial>>) {
    let (paths, trips) = plan(&sim.sim.world);
    let coats = [rgb(96, 70, 48), rgb(58, 62, 70), rgb(110, 40, 36), rgb(72, 86, 60)];
    let dresses = [rgb(120, 40, 40), rgb(60, 70, 110), rgb(96, 88, 60), rgb(70, 50, 70)];
    let horses = [rgb(110, 72, 44), rgb(60, 44, 34), rgb(150, 140, 130), rgb(170, 120, 70)];
    let ours = if PLAYER == Side::French { Uniform::french_line() } else { Uniform::british_line() };
    let mut kit = Vec::new();
    for l in 0..4u8 {
        let i = l as usize;
        kit.push((Part::Man(l), meshes.add(meshes::villager(coats[i], rgb(150, 130, 100), rgb(30, 26, 22)))));
        kit.push((Part::Woman(l), meshes.add(meshes::countrywoman(dresses[i], coats[(i + 1) % 4]))));
        kit.push((Part::Horse(l), meshes.add(draught_horse(horses[i]))));
    }
    for l in 0..3u8 {
        kit.push((Part::Cart(l), meshes.add(cart(l))));
    }
    kit.push((Part::Wagon(false), meshes.add(wagon(false))));
    kit.push((Part::Wagon(true), meshes.add(wagon(true))));
    let (hussar, dragoon) = (meshes::french_hussar(), meshes::allied_dragoon());
    let (rider_ours, rider_post) = if PLAYER == Side::French { (hussar, dragoon) } else { (dragoon, hussar) };
    kit.push((Part::Rider(true), meshes.add(meshes::horseman(&rider_ours, horses[0]))));
    // The post rider: a civilian courier in a plain coat.
    let post = Uniform { coat: rgb(70, 90, 60), facings: rgb(200, 160, 60), trousers: rgb(150, 130, 100), hat: rgb(30, 26, 22), ..rider_post };
    kit.push((Part::Rider(false), meshes.add(meshes::horseman(&post, horses[2]))));
    kit.push((Part::Soldier, meshes.add(meshes::soldier(&ours))));
    kit.push((Part::Officer, meshes.add(meshes::officer(&ours, PLAYER != Side::French))));
    let base = StandardMaterial { base_color: Color::WHITE, perceptual_roughness: 0.7, double_sided: true, cull_mode: None, ..default() };
    let fig = figs.add(FigureMaterial { base, extension: Gait { gait: Vec4::new(0.4, 0.04, 0.0, 0.0), ..default() } });
    for k in 0..POOL {
        commands.spawn((
            Slot(k),
            Mesh3d(kit[0].1.clone()),
            MeshMaterial3d(fig.clone()),
            MeshTag::new(0),
            Transform::from_scale(Vec3::ZERO),
            Hidable,
            DespawnOnExit(AppState::Battle),
        ));
    }
    commands.insert_resource(Roads { paths, trips, shown: Vec::new(), kit, replan: 0.0 });
}

/// How many pool slots a trip takes.
fn parts(kind: Kind) -> usize {
    match kind {
        Kind::Walker | Kind::Rider => 1,
        Kind::Cart => 2,
        Kind::Wagon => 3,
        Kind::Squad => 9,
    }
}

/// Choose what is drawn: near the focus, clear of the troops, by day.
fn pick(s: Res<SimRes>, rig: Res<CamRig>, day: Res<Daylight>, time: Res<Time>, mut roads: ResMut<Roads>) {
    roads.replan -= time.delta_secs();
    if roads.replan > 0.0 {
        return;
    }
    roads.replan = 1.0;
    let mut shown: Vec<(f32, usize)> = Vec::new();
    if rig.dist < crate::bands::FIGURES_MAX_M {
        let sim = &s.sim;
        let troops: Vec<Vec2> = sim.bns.iter().filter(|b| b.alive > 0).map(|b| Vec2::from(b.pos.to_f32())).collect();
        let night = day.dusk > 0.5;
        let t = time.elapsed_secs();
        for (i, trip) in roads.trips.iter().enumerate() {
            if night && trip.kind != Kind::Rider {
                continue;
            }
            let path = &roads.paths[trip.way as usize];
            let (s_at, _, _) = trip.at(t);
            let (p, _) = path.at(s_at);
            let d = p.distance(rig.focus);
            if d > NEAR_M || troops.iter().any(|q| q.distance(p) < CLEAR_M) {
                continue;
            }
            shown.push((d, i));
        }
    }
    shown.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut used = 0;
    roads.shown = shown
        .into_iter()
        .filter(|&(_, i)| {
            used += parts(roads.trips[i].kind);
            used <= POOL
        })
        .map(|(_, i)| i)
        .collect();
}

/// One figure or vehicle to draw this frame.
struct Draw {
    part: Part,
    p: Vec2,
    dir: Vec2,
    tag: u32,
}

/// The pieces of a trip at time `t`: each a distance back along the road
/// from the head, a step to the right, and what it is.
fn pieces(trip: &Trip, path: &Path, i: usize, t: f32, out: &mut Vec<Draw>) {
    let (s, sign, moving) = trip.at(t);
    let w = path.kind.width_m();
    let gait = if moving { TAG_MOVING } else { TAG_EASE };
    let seed = i as u32 & 0xffff;
    let mut put = |back: f32, right: f32, part: Part, tag: u32| {
        let (p, run) = path.at(s - back * sign);
        let dir = run * sign;
        let r = Vec2::new(dir.y, -dir.x);
        out.push(Draw { part, p: p + r * right, dir, tag: tag | seed });
    };
    let lane = w * 0.25;
    match trip.kind {
        Kind::Walker => {
            let l = trip.look % 4;
            // Walkers keep to the verge, whichever side they like.
            let side = if trip.look >= 4 { 1.0 } else { -1.0 };
            let right = if path.kind <= WayKind::Path { 0.0 } else { side * w * 0.42 };
            if trip.look.is_multiple_of(2) {
                put(0.0, right, Part::Woman(l), gait | TAG_FOLK | (1 << 23));
            } else {
                put(0.0, right, Part::Man(l), gait | TAG_FOLK);
            }
        }
        Kind::Cart => {
            put(0.0, lane, Part::Horse(trip.look % 4), gait | TAG_QUAD);
            put(0.0, lane, Part::Cart(trip.look % 3), TAG_STILL);
        }
        Kind::Wagon => {
            put(0.0, lane - 0.45, Part::Horse(trip.look % 4), gait | TAG_QUAD);
            put(0.0, lane + 0.45, Part::Horse((trip.look + 1) % 4), gait | TAG_QUAD);
            put(0.0, lane, Part::Wagon(trip.look.is_multiple_of(3)), TAG_STILL);
        }
        Kind::Rider => put(0.0, lane, Part::Rider(!trip.look.is_multiple_of(3)), gait | TAG_QUAD),
        Kind::Squad => {
            put(0.0, lane, Part::Officer, gait);
            for k in 0..8u32 {
                let back = 1.6 + (k / 2) as f32 * 1.1;
                let right = lane + if k.is_multiple_of(2) { -0.35 } else { 0.35 };
                // In step: one seed for the file.
                put(back, right, Part::Soldier, gait);
            }
        }
    }
}

fn travel(
    s: Res<SimRes>,
    time: Res<Time>,
    origin: Res<Origin>,
    roads: Res<Roads>,
    mut draws: Local<Vec<Draw>>,
    mut q: Query<(&Slot, &mut Transform, &mut Mesh3d, &mut MeshTag)>,
) {
    let t = time.elapsed_secs();
    let world = &s.sim.world;
    draws.clear();
    for &i in &roads.shown {
        let trip = &roads.trips[i];
        pieces(trip, &roads.paths[trip.way as usize], i, t, &mut draws);
    }
    for (slot, mut tr, mut mesh, mut tag) in &mut q {
        let Some(d) = draws.get(slot.0) else {
            tr.set_if_neq(Transform::from_scale(Vec3::ZERO));
            continue;
        };
        let h = world.height_f32(d.p.x, d.p.y);
        if h < 0.3 {
            tr.set_if_neq(Transform::from_scale(Vec3::ZERO));
            continue;
        }
        if let Some((_, handle)) = roads.kit.iter().find(|(p, _)| *p == d.part)
            && mesh.0 != *handle
        {
            mesh.0 = handle.clone();
        }
        tag.set_if_neq(MeshTag::new(d.tag));
        let rot = Transform::IDENTITY.looking_to(Vec3::new(d.dir.x, 0.0, -d.dir.y), Vec3::Y).rotation;
        *tr = Transform { translation: crate::to3(&origin, d.p.x, d.p.y, h), rotation: rot, scale: Vec3::ONE };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bend() -> Path {
        let pts = vec![Vec2::ZERO, Vec2::new(100.0, 0.0), Vec2::new(100.0, 50.0)];
        let cum = vec![0.0, 100.0, 150.0];
        Path { pts, cum, kind: WayKind::Road }
    }

    /// Distance along a road finds the right point, round the bend too.
    #[test]
    fn a_road_is_followed_round_its_bends() {
        let p = bend();
        assert_eq!(p.len(), 150.0);
        let (a, d) = p.at(40.0);
        assert!((a - Vec2::new(40.0, 0.0)).length() < 1e-3 && d == Vec2::X);
        let (a, d) = p.at(120.0);
        assert!((a - Vec2::new(100.0, 20.0)).length() < 1e-3 && d == Vec2::Y);
        assert_eq!(p.at(-5.0).0, Vec2::ZERO);
        assert_eq!(p.at(500.0).0, Vec2::new(100.0, 50.0));
    }

    /// A trip goes out along its stretch, pauses, comes back and pauses.
    #[test]
    fn trips_go_there_and_back() {
        let trip = Trip { way: 0, kind: Kind::Cart, s0: 10.0, s1: 80.0, phase: 0.0, look: 0 };
        let (s, sign, moving) = trip.at(10.0);
        assert!(moving && sign > 0.0 && (s - 24.0).abs() < 1e-3);
        let (s, _, moving) = trip.at(60.0);
        assert!(!moving && s == 80.0);
        for k in 0..400 {
            let (s, _, _) = trip.at(k as f32 * 0.9);
            assert!((9.99..=80.01).contains(&s));
        }
    }

    /// The island's roads carry traffic, more on the great roads, and
    /// wagons and soldiers only where wheels and files can go.
    #[test]
    fn the_roads_are_busy() {
        let world = World::generate(rl_world::WorldParams { seed: 1809, size_m: 6_144, spacing_m: 16 });
        let (paths, trips) = plan(&world);
        assert!(trips.len() > 40, "trips {}", trips.len());
        for trip in &trips {
            let p = &paths[trip.way as usize];
            assert!(trip.s0 >= 0.0 && trip.s1 <= p.len() && trip.s1 >= 0.0 && trip.s0 <= p.len());
            if trip.kind != Kind::Walker {
                assert!(p.kind.wheeled(), "{:?} on a {:?}", trip.kind, p.kind);
            }
            if matches!(trip.kind, Kind::Squad | Kind::Wagon) {
                assert!(p.kind >= WayKind::Road);
            }
        }
        assert!(trips.iter().any(|t| t.kind == Kind::Cart));
        assert!(trips.iter().any(|t| t.kind == Kind::Walker));
    }
}
