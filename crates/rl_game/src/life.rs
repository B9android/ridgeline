//! graphics: the country goes on around the war. Townsfolk walk between the
//! houses and the square, farmers go out to their fields, cows graze the
//! pastures and sheep the heath, deer browse at the edges of the woods, and
//! flocks of birds wheel over the field by day. Folk go indoors at night,
//! and everyone, deer included, keeps clear of the troops.
//!
//! Everything here is placed from the world and moves on the clock alone
//! (walk there, linger, walk back), so it costs no state and never touches
//! the sim. Only what is near the camera is drawn, in the figures band.

use crate::{
    AppState, GameSet, Origin,
    camera::CamRig,
    meshes::{self, MeshBuilder, rgb},
    sim_bridge::SimRes,
    sky::Daylight,
    units::{FigureMaterial, Gait, Hidable, TAG_EASE, TAG_MOVING, TAG_QUAD},
};
use bevy::{mesh::MeshTag, prelude::*};
use rl_world::{BuildingKind, Ground, World};

pub struct LifePlugin;

impl Plugin for LifePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(AppState::Battle), setup).add_systems(Update, (pick, walk, birds).chain().in_set(GameSet::Present));
    }
}

/// Folk and beasts drawn at once, at most.
const POOL: usize = 700;
const BIRDS: u32 = 60;
/// Drawn within this distance of the camera's focus, metres.
const NEAR_M: f32 = 650.0;
/// Keep at least this far from any battalion on the field, metres.
const CLEAR_M: f32 = 140.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Man,
    Woman,
    Farmer,
    Cow,
    Sheep,
    Deer,
}

impl Kind {
    fn quad(self) -> bool {
        matches!(self, Kind::Cow | Kind::Sheep | Kind::Deer)
    }
    fn scale(self) -> f32 {
        match self {
            Kind::Sheep => 0.55,
            Kind::Deer => 0.78,
            _ => 1.0,
        }
    }
    /// Walking pace, m/s, and how long it lingers at each end, s.
    fn pace(self) -> (f32, f32) {
        match self {
            Kind::Man | Kind::Woman => (1.3, 25.0),
            Kind::Farmer => (1.1, 90.0),
            Kind::Cow => (0.35, 60.0),
            Kind::Sheep => (0.4, 40.0),
            Kind::Deer => (0.6, 45.0),
        }
    }
    fn folk(self) -> bool {
        matches!(self, Kind::Man | Kind::Woman | Kind::Farmer)
    }
}

/// One walker: goes from `a` to `b`, lingers, and comes back, forever.
#[derive(Clone, Copy, Debug)]
pub struct Walker {
    pub kind: Kind,
    pub a: Vec2,
    pub b: Vec2,
    pub phase: f32,
    pub look: u8,
}

impl Walker {
    /// Where it is at time `t` (s), which way it faces, and whether it walks.
    pub fn at(&self, t: f32) -> (Vec2, Vec2, bool) {
        let (pace, rest) = self.kind.pace();
        let d = self.a.distance(self.b).max(0.01);
        let go = d / pace;
        let cycle = 2.0 * (go + rest);
        let k = (t / cycle + self.phase).fract() * cycle;
        let dir = (self.b - self.a) / d;
        if k < go {
            (self.a + dir * pace * k, dir, true)
        } else if k < go + rest {
            (self.b, dir, false)
        } else if k < 2.0 * go + rest {
            (self.b - dir * pace * (k - go - rest), -dir, true)
        } else {
            (self.a, -dir, false)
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

/// Everyone who lives on the island, placed once from the world.
pub fn populate(world: &World) -> Vec<Walker> {
    let mut v = Vec::new();
    let seed = world.params.seed as u32;
    let open = |x: f32, y: f32| matches!(world.ground_at_m(x as i64, y as i64), Ground::Grass | Ground::Pasture | Ground::Field | Ground::Heath | Ground::Road | Ground::Town);
    // Townsfolk: about every other house has someone out, walking to a
    // neighbour's door or to the middle of the place.
    for (i, b) in world.buildings.iter().enumerate() {
        let i = i as u32;
        let home = Vec2::from(b.centre_m());
        let u = Vec2::new(b.ux as f32, b.uy as f32) / 1024.0;
        let front = home + Vec2::new(-u.y, u.x) * (b.half_w_dm as f32 / 10.0 + 1.5);
        match b.kind {
            BuildingKind::House | BuildingKind::Townhouse | BuildingKind::Inn if hash(seed ^ i, 1) < 0.55 => {
                let centre = world.settlements.get(b.settlement as usize).map(|s| Vec2::new(s.pos.x.to_num(), s.pos.y.to_num()));
                let to = match centre {
                    Some(c) if hash(i, 2) < 0.4 && c.distance(front) < 220.0 => c + Vec2::new(hash(i, 3) - 0.5, hash(i, 4) - 0.5) * 16.0,
                    _ => front + Vec2::from_angle(hash(i, 5) * 6.28) * (12.0 + hash(i, 6) * 30.0),
                };
                if open(to.x, to.y) {
                    let kind = if hash(i, 7) < 0.45 { Kind::Woman } else { Kind::Man };
                    v.push(Walker { kind, a: front, b: to, phase: hash(i, 8), look: (hash(i, 9) * 4.0) as u8 });
                }
            }
            BuildingKind::Farmhouse => {
                // The farmer out to a field, and stock at pasture nearby.
                for k in 0..12u32 {
                    let p = front + Vec2::from_angle(hash(i, 20 + k) * 6.28) * (30.0 + hash(i, 40 + k) * 70.0);
                    if world.ground_at_m(p.x as i64, p.y as i64) == Ground::Field {
                        v.push(Walker { kind: Kind::Farmer, a: front, b: p, phase: hash(i, 60), look: (hash(i, 61) * 4.0) as u8 });
                        break;
                    }
                }
                for k in 0..12u32 {
                    let p = front + Vec2::from_angle(hash(i, 70 + k) * 6.28) * (25.0 + hash(i, 90 + k) * 60.0);
                    if matches!(world.ground_at_m(p.x as i64, p.y as i64), Ground::Pasture | Ground::Grass) {
                        let n = 2 + (hash(i, 100) * 4.0) as u32;
                        for c in 0..n {
                            let a = p + Vec2::new(hash(i, 110 + c) - 0.5, hash(i, 120 + c) - 0.5) * 14.0;
                            let b = a + Vec2::from_angle(hash(i, 130 + c) * 6.28) * 6.0;
                            v.push(Walker { kind: Kind::Cow, a, b, phase: hash(i, 140 + c), look: (hash(i, 150 + c) * 4.0) as u8 });
                        }
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    // Sheep on the heath and pasture, deer at the woods' edges: a coarse grid.
    let size = world.size_m() as f32;
    let step = 260.0;
    let n = (size / step) as u32;
    for gj in 0..n {
        for gi in 0..n {
            let k = gj * 1000 + gi;
            let p = Vec2::new((gi as f32 + hash(seed ^ k, 1)) * step, (gj as f32 + hash(seed ^ k, 2)) * step);
            let g = world.ground_at_m(p.x as i64, p.y as i64);
            if matches!(g, Ground::Heath | Ground::Pasture) && hash(k, 3) < 0.3 {
                for c in 0..(5 + (hash(k, 4) * 7.0) as u32) {
                    let a = p + Vec2::new(hash(k, 10 + c) - 0.5, hash(k, 30 + c) - 0.5) * 22.0;
                    let b = a + Vec2::from_angle(hash(k, 50 + c) * 6.28) * 4.0;
                    v.push(Walker { kind: Kind::Sheep, a, b, phase: hash(k, 70 + c), look: 0 });
                }
            }
            if g == Ground::Forest && hash(k, 5) < 0.35 {
                // Step out of the wood to its edge.
                let out = (0..8u32).map(|d| p + Vec2::from_angle(d as f32 * 0.785) * 45.0).find(|q| open(q.x, q.y));
                if let Some(edge) = out {
                    for c in 0..(2 + (hash(k, 6) * 4.0) as u32) {
                        let a = edge + Vec2::new(hash(k, 80 + c) - 0.5, hash(k, 90 + c) - 0.5) * 12.0;
                        let b = a + (edge - p).normalize_or(Vec2::X) * 8.0 + Vec2::new(hash(k, 95 + c) - 0.5, 0.0) * 6.0;
                        v.push(Walker { kind: Kind::Deer, a, b, phase: hash(k, 99 + c), look: 0 });
                    }
                }
            }
        }
    }
    v
}

/// A cow, sheep or deer, built on the horse's frame so the gait and the
/// grazing in `figure.wesl` fit: legs at z = -0.65 and 0.6, head forward.
fn beast(kind: Kind, look: u8) -> Mesh {
    let mut m = MeshBuilder::default();
    let t = Transform::IDENTITY;
    let (hide, belly, legs) = match (kind, look % 4) {
        (Kind::Cow, 0) => (rgb(120, 74, 44), rgb(236, 230, 220), rgb(120, 74, 44)),
        (Kind::Cow, 1) => (rgb(30, 28, 26), rgb(236, 232, 224), rgb(236, 232, 224)),
        (Kind::Cow, 2) => (rgb(168, 112, 60), rgb(168, 112, 60), rgb(150, 100, 56)),
        (Kind::Cow, _) => (rgb(200, 184, 150), rgb(220, 206, 176), rgb(200, 184, 150)),
        (Kind::Sheep, _) => (rgb(226, 220, 204), rgb(214, 208, 190), rgb(36, 32, 30)),
        _ => (rgb(140, 92, 54), rgb(200, 170, 130), rgb(120, 80, 48)),
    };
    let black = rgb(26, 22, 20);
    let thick = if kind == Kind::Deer { 0.045 } else { 0.07 };
    for (x, z) in [(-0.18, -0.65), (0.18, -0.65), (-0.18, 0.6), (0.18, 0.6)] {
        m.cuboid(&t, Vec3::new(x, 0.42, z), Vec3::new(thick, 0.42, thick + 0.01), legs);
        m.cuboid(&t, Vec3::new(x, 0.04, z), Vec3::new(thick + 0.005, 0.04, thick + 0.015), black);
    }
    match kind {
        Kind::Sheep => {
            m.blob(Vec3::new(0.0, 1.1, 0.0), Vec3::new(0.42, 0.38, 0.85), 0.0, hide);
            m.cuboid(&t, Vec3::new(0.0, 1.35, -0.95), Vec3::new(0.13, 0.15, 0.2), legs);
        }
        _ => {
            m.cuboid(&t, Vec3::new(0.0, 1.1, 0.0), Vec3::new(0.28, 0.28, 0.82), hide);
            m.cuboid(&t, Vec3::new(0.0, 0.86, 0.0), Vec3::new(0.26, 0.05, 0.7), belly);
            let neck = Transform::from_xyz(0.0, 1.3, -0.82).with_rotation(Quat::from_rotation_x(if kind == Kind::Deer { 0.55 } else { 1.1 }));
            m.cuboid(&neck, Vec3::ZERO, Vec3::new(0.12, 0.28, 0.14), hide);
            let hy = if kind == Kind::Deer { 1.62 } else { 1.35 };
            m.cuboid(&t, Vec3::new(0.0, hy, -1.05), Vec3::new(0.11, 0.12, 0.22), hide);
            m.cuboid(&t, Vec3::new(0.0, hy - 0.02, -1.25), Vec3::new(0.08, 0.08, 0.05), black);
            if kind == Kind::Cow {
                m.cuboid(&t, Vec3::new(0.0, hy + 0.13, -1.0), Vec3::new(0.2, 0.02, 0.02), rgb(220, 210, 180));
                m.cuboid(&t, Vec3::new(0.0, 1.08, 0.9), Vec3::new(0.03, 0.3, 0.03), hide);
            } else {
                // Antlers and a white scut.
                for x in [-0.07f32, 0.07] {
                    let a = Transform::from_xyz(x, hy + 0.25, -0.98).with_rotation(Quat::from_rotation_z(x * 4.0));
                    m.cuboid(&a, Vec3::ZERO, Vec3::new(0.012, 0.16, 0.012), rgb(190, 170, 140));
                    m.cuboid(&a, Vec3::new(0.0, 0.1, -0.06), Vec3::new(0.01, 0.01, 0.07), rgb(190, 170, 140));
                }
                m.cuboid(&t, Vec3::new(0.0, 1.2, 0.86), Vec3::new(0.06, 0.08, 0.03), rgb(240, 236, 228));
            }
        }
    }
    m.build()
}

/// A bird with its wings out, unit span. Scaling Y flaps the wings.
fn bird_mesh() -> Mesh {
    let mut m = MeshBuilder::default();
    let c = [0.12, 0.11, 0.1, 1.0];
    m.cuboid(&Transform::IDENTITY, Vec3::ZERO, Vec3::new(0.05, 0.04, 0.16), c);
    for s in [-1.0f32, 1.0] {
        m.tri(Vec3::new(0.0, 0.0, -0.06), Vec3::new(s * 0.5, 0.18, 0.02), Vec3::new(0.0, 0.0, 0.08), c);
    }
    m.build()
}

#[derive(Resource)]
struct Folk {
    all: Vec<Walker>,
    /// Indices into `all` drawn now.
    shown: Vec<usize>,
    meshes: Vec<(Kind, u8, Handle<Mesh>)>,
    replan: f32,
}

#[derive(Component)]
struct Slot(usize);
#[derive(Component)]
struct Bird(u32);

fn setup(
    mut commands: Commands,
    sim: Res<SimRes>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut figs: ResMut<Assets<FigureMaterial>>,
) {
    let all = populate(&sim.sim.world);
    let mut kit = Vec::new();
    let coats = [rgb(96, 70, 48), rgb(58, 62, 70), rgb(110, 40, 36), rgb(72, 86, 60)];
    let dresses = [rgb(120, 40, 40), rgb(60, 70, 110), rgb(96, 88, 60), rgb(70, 50, 70)];
    for look in 0..4u8 {
        let l = look as usize;
        kit.push((Kind::Man, look, meshes.add(meshes::villager(coats[l], rgb(150, 130, 100), rgb(30, 26, 22)))));
        kit.push((Kind::Farmer, look, meshes.add(meshes::villager(rgb(180, 170, 140), coats[l], rgb(150, 120, 70)))));
        kit.push((Kind::Woman, look, meshes.add(meshes::countrywoman(dresses[l], coats[(l + 1) % 4]))));
        kit.push((Kind::Cow, look, meshes.add(beast(Kind::Cow, look))));
    }
    kit.push((Kind::Sheep, 0, meshes.add(beast(Kind::Sheep, 0))));
    kit.push((Kind::Deer, 0, meshes.add(beast(Kind::Deer, 0))));
    let base = StandardMaterial { base_color: Color::WHITE, perceptual_roughness: 0.7, double_sided: true, cull_mode: None, ..default() };
    let fig = figs.add(FigureMaterial { base, extension: Gait { gait: Vec4::new(0.4, 0.04, 0.0, 0.0), ..default() } });
    for k in 0..POOL {
        commands.spawn((Slot(k), Mesh3d(kit[0].2.clone()), MeshMaterial3d(fig.clone()), MeshTag::new(0), Transform::from_scale(Vec3::ZERO), Hidable, DespawnOnExit(AppState::Battle)));
    }
    let bird = meshes.add(bird_mesh());
    let ink = mats.add(StandardMaterial { base_color: Color::srgb(0.1, 0.1, 0.1), double_sided: true, cull_mode: None, ..default() });
    for k in 0..BIRDS {
        commands.spawn((Bird(k), Mesh3d(bird.clone()), MeshMaterial3d(ink.clone()), Transform::from_scale(Vec3::ZERO), bevy::light::NotShadowCaster, DespawnOnExit(AppState::Battle)));
    }
    commands.insert_resource(Folk { all, shown: Vec::new(), meshes: kit, replan: 0.0 });
}

/// Choose who is drawn: near the focus, clear of the troops, folk only by day.
fn pick(s: Res<SimRes>, rig: Res<CamRig>, day: Res<Daylight>, time: Res<Time>, mut folk: ResMut<Folk>) {
    folk.replan -= time.delta_secs();
    if folk.replan > 0.0 {
        return;
    }
    folk.replan = 1.0;
    let sim = &s.sim;
    let troops: Vec<Vec2> = sim.bns.iter().filter(|b| b.alive > 0).map(|b| Vec2::from(b.pos.to_f32())).collect();
    let indoors = day.dusk > 0.5;
    let near = rig.focus;
    let mut shown: Vec<(f32, usize)> = Vec::new();
    if rig.dist < crate::bands::FIGURES_MAX_M {
        for (i, w) in folk.all.iter().enumerate() {
            let d = w.a.distance(near);
            if d > NEAR_M || (indoors && w.kind.folk()) {
                continue;
            }
            if troops.iter().any(|t| t.distance(w.a) < CLEAR_M || t.distance(w.b) < CLEAR_M) {
                continue;
            }
            shown.push((d, i));
        }
    }
    shown.sort_by(|a, b| a.0.total_cmp(&b.0));
    folk.shown = shown.into_iter().take(POOL).map(|(_, i)| i).collect();
}

fn walk(
    s: Res<SimRes>,
    time: Res<Time>,
    origin: Res<Origin>,
    folk: Res<Folk>,
    mut q: Query<(&Slot, &mut Transform, &mut Mesh3d, &mut MeshTag)>,
) {
    let t = time.elapsed_secs();
    let w = &s.sim.world;
    for (slot, mut tr, mut mesh, mut tag) in &mut q {
        let Some(&i) = folk.shown.get(slot.0) else {
            tr.set_if_neq(Transform::from_scale(Vec3::ZERO));
            continue;
        };
        let walker = &folk.all[i];
        let look = if matches!(walker.kind, Kind::Sheep | Kind::Deer) { 0 } else { walker.look % 4 };
        if let Some((_, _, h)) = folk.meshes.iter().find(|(k, l, _)| *k == walker.kind && *l == look)
            && mesh.0 != *h
        {
            mesh.0 = h.clone();
        }
        let (p, dir, moving) = walker.at(t);
        let h = w.height_f32(p.x, p.y);
        if h < 0.3 {
            tr.set_if_neq(Transform::from_scale(Vec3::ZERO));
            continue;
        }
        let bits = (i as u32 & 0xffff)
            | if moving { TAG_MOVING } else { TAG_EASE }
            | if walker.kind.quad() { TAG_QUAD } else { 0 }
            | if walker.kind == Kind::Woman { crate::units::TAG_FOLK | (1 << 23) } else { crate::units::TAG_FOLK };
        tag.set_if_neq(MeshTag::new(bits));
        let rot = Transform::IDENTITY.looking_to(Vec3::new(dir.x, 0.0, -dir.y), Vec3::Y).rotation;
        *tr = Transform { translation: crate::to3(&origin, p.x, p.y, h), rotation: rot, scale: Vec3::splat(walker.kind.scale()) };
    }
}

/// Flocks wheeling over the field by day, wings beating and gliding.
fn birds(time: Res<Time>, rig: Res<CamRig>, day: Res<Daylight>, origin: Res<Origin>, s: Res<SimRes>, mut q: Query<(&Bird, &mut Transform)>) {
    let t = time.elapsed_secs();
    let on = day.dusk < 0.4 && rig.dist < 1_200.0 && !matches!(s.sim.weather.sky, rl_sim::weather::Sky::Storm);
    for (b, mut tr) in &mut q {
        if !on {
            tr.set_if_neq(Transform::from_scale(Vec3::ZERO));
            continue;
        }
        let flock = b.0 / 20;
        let k = b.0 % 20;
        // Each flock circles its own point near the focus, the birds strung
        // out behind the leader.
        let centre = rig.focus + Vec2::new(hash(flock, 1) - 0.5, hash(flock, 2) - 0.5) * 500.0;
        let r = 60.0 + 50.0 * hash(flock, 3);
        let speed = 0.12 + 0.05 * hash(flock, 4);
        let a = t * speed + flock as f32 * 2.0 - k as f32 * 0.035;
        let wobble = Vec2::new((t * 0.7 + k as f32).sin(), (t * 0.9 + k as f32 * 1.3).cos()) * (3.0 + k as f32 * 0.4);
        let p = centre + Vec2::new(a.cos(), a.sin()) * (r + k as f32 * 1.5) + wobble;
        let h = s.sim.world.height_f32(p.x, p.y).max(0.0) + 45.0 + 25.0 * hash(flock, 5) + (t * 0.5 + k as f32).sin() * 3.0;
        let dir = Vec2::new(-a.sin(), a.cos());
        let flap = if (t * 0.3 + k as f32 * 0.7).sin() > -0.2 { (t * 9.0 + k as f32).sin() } else { 0.3 };
        let size = 0.9 + 0.3 * hash(b.0, 7);
        *tr = Transform::from_translation(crate::to3(&origin, p.x, p.y, h))
            .looking_to(Vec3::new(dir.x, 0.0, -dir.y), Vec3::Y)
            .with_scale(Vec3::new(size, flap * size, size));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A walker goes out, lingers, comes back and lingers, and is always on
    /// the line between its two ends.
    #[test]
    fn walkers_go_there_and_back() {
        let w = Walker { kind: Kind::Man, a: Vec2::ZERO, b: Vec2::new(13.0, 0.0), phase: 0.0, look: 0 };
        let (p, d, moving) = w.at(5.0);
        assert!(moving && d.x > 0.0 && (p.x - 6.5).abs() < 0.01);
        let (p, _, moving) = w.at(20.0);
        assert!(!moving && p.x == 13.0);
        let (p, d, moving) = w.at(40.0);
        assert!(moving && d.x < 0.0 && p.x < 13.0 && p.x > 0.0);
        for k in 0..200 {
            let (p, _, _) = w.at(k as f32 * 0.7);
            assert!(p.y == 0.0 && (-0.01..=13.01).contains(&p.x));
        }
    }

    /// The island is lived in: folk in the towns, beasts in the country.
    #[test]
    fn the_island_is_lived_in() {
        let world = World::generate(rl_world::WorldParams { seed: 1809, size_m: 6_144, spacing_m: 16 });
        let all = populate(&world);
        let count = |k: Kind| all.iter().filter(|w| w.kind == k).count();
        assert!(count(Kind::Man) + count(Kind::Woman) > 20, "townsfolk {}", count(Kind::Man) + count(Kind::Woman));
        assert!(count(Kind::Cow) + count(Kind::Sheep) + count(Kind::Deer) > 20, "beasts");
        assert!(all.iter().all(|w| w.a.is_finite() && w.b.is_finite()));
    }
}
