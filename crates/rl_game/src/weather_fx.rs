//! graphics: the weather close up. Rain splashes on the ground around the
//! camera; lightning forks down out of a storm, lights the field and is
//! followed by thunder, late by the distance; on a cold day the men's breath
//! (and the horses') smokes; in snow and mud the men leave footprints where
//! they walk; a strong wind blows leaves across the field. The rain falling,
//! hail and snowflakes are in `weather.rs`, puddles and mud in the ground
//! shader.
//!
//! Render only: reads the sim's weather and soldiers, never writes.

use crate::{AppState, GameSet, Origin, camera::CamRig, meshes::MeshBuilder, sim_bridge::SimRes, sky::Sun};
use bevy::prelude::*;
use rl_sim::{SoldierState, weather::Sky};

pub struct WeatherFxPlugin;

impl Plugin for WeatherFxPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Storm>()
            .add_systems(OnEnter(AppState::Battle), setup)
            .add_systems(Update, (splash, breath, prints, leaves).in_set(GameSet::Present))
            .add_systems(Update, lightning.in_set(GameSet::Present).after(crate::sky::update_sun));
    }
}

const SPLASHES: u32 = 360;
const PUFFS: u32 = 260;
const PRINTS: u32 = 6000;
const LEAVES: u32 = 220;

#[derive(Component)]
struct Splash(u32);
#[derive(Component)]
struct Puff {
    at: Vec3,
    born: f32,
    drift: Vec3,
}
#[derive(Component)]
struct Print(u32);
#[derive(Component)]
struct Leaf(u32);
#[derive(Component)]
struct Bolt;

#[derive(Resource)]
struct FxKit {
    snow_print: Handle<StandardMaterial>,
    mud_print: Handle<StandardMaterial>,
    bolt_meshes: Vec<Handle<Mesh>>,
    next_print: u32,
}

/// The storm's lightning: when the next strike comes, the flash now, and
/// thunder on its way.
#[derive(Resource, Default)]
pub struct Storm {
    next: f32,
    flash_at: f32,
    strikes: u32,
    thunder: Vec<(f32, f32)>,
    /// 0..1 this frame, for anything that wants to flicker with it.
    pub flash: f32,
}

fn hash(i: u32, k: u32) -> f32 {
    let mut x = i.wrapping_mul(0x9E37_79B9) ^ k.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    (x & 0xFFFF) as f32 / 65536.0
}

/// A flat ring lying on the ground, unit radius.
fn ring() -> Mesh {
    let mut m = MeshBuilder::default();
    let n = 10;
    for k in 0..n {
        let a0 = k as f32 / n as f32 * std::f32::consts::TAU;
        let a1 = (k + 1) as f32 / n as f32 * std::f32::consts::TAU;
        let p = |a: f32, r: f32| Vec3::new(a.cos() * r, 0.0, a.sin() * r);
        m.quad(p(a0, 1.0), p(a0, 0.78), p(a1, 0.78), p(a1, 1.0), [1.0; 4]);
    }
    m.build()
}

/// A boot print: a small rounded sole, lying flat, toe toward -Z.
fn sole() -> Mesh {
    let mut m = MeshBuilder::default();
    let c = [1.0; 4];
    let y = 0.0;
    let pts = [(-0.05, 0.13), (0.05, 0.13), (0.06, 0.0), (0.05, -0.12), (0.0, -0.15), (-0.05, -0.12), (-0.06, 0.0)];
    for k in 1..pts.len() - 1 {
        let (a, b, d) = (pts[0], pts[k + 1], pts[k]);
        m.tri(Vec3::new(a.0, y, a.1), Vec3::new(b.0, y, b.1), Vec3::new(d.0, y, d.1), c);
    }
    m.build()
}

/// A forked bolt from the cloud base to the ground, unit height, as thin
/// boxes along a jagged path, with a branch or two.
fn bolt(seed: u32) -> Mesh {
    let mut m = MeshBuilder::default();
    let white = [1.0; 4];
    let walk = |m: &mut MeshBuilder, start: Vec3, steps: u32, drop: f32, salt: u32, width: f32| {
        let mut p = start;
        for k in 0..steps {
            let q = p + Vec3::new((hash(seed + salt, k) - 0.5) * 0.12, -drop, (hash(seed + salt, k + 99) - 0.5) * 0.12);
            let mid = (p + q) / 2.0;
            let len = p.distance(q);
            let rot = Quat::from_rotation_arc(Vec3::Y, (q - p).normalize());
            m.cuboid(&Transform::from_translation(mid).with_rotation(rot), Vec3::ZERO, Vec3::new(width, len / 2.0, width), white);
            p = q;
        }
        p
    };
    walk(&mut m, Vec3::new(0.0, 1.0, 0.0), 14, 1.0 / 14.0, 0, 0.004);
    for b in 0..2 {
        let at = Vec3::new((hash(seed, 300 + b) - 0.5) * 0.1, 0.75 - b as f32 * 0.25, 0.0);
        walk(&mut m, at, 5, 0.04, 500 + b, 0.0025);
    }
    m.build()
}

fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<StandardMaterial>>) {
    let ring = meshes.add(ring());
    let splash_mat = mats.add(StandardMaterial { base_color: Color::srgba(0.85, 0.88, 0.95, 0.5), alpha_mode: AlphaMode::Blend, unlit: true, ..default() });
    for i in 0..SPLASHES {
        commands.spawn((Splash(i), Mesh3d(ring.clone()), MeshMaterial3d(splash_mat.clone()), Transform::from_scale(Vec3::ZERO), bevy::light::NotShadowCaster, DespawnOnExit(AppState::Battle)));
    }
    let mut puff_mesh = MeshBuilder::default();
    puff_mesh.blob(Vec3::ZERO, Vec3::ONE, 0.0, [1.0; 4]);
    let puff_mesh = meshes.add(puff_mesh.build());
    let puff_mat = mats.add(StandardMaterial { base_color: Color::srgba(0.95, 0.96, 1.0, 0.28), alpha_mode: AlphaMode::Blend, unlit: true, ..default() });
    for _ in 0..PUFFS {
        commands.spawn((
            Puff { at: Vec3::ZERO, born: -10.0, drift: Vec3::ZERO },
            Mesh3d(puff_mesh.clone()),
            MeshMaterial3d(puff_mat.clone()),
            Transform::from_scale(Vec3::ZERO),
            bevy::light::NotShadowCaster,
            DespawnOnExit(AppState::Battle),
        ));
    }
    let sole = meshes.add(sole());
    let snow_print = mats.add(StandardMaterial { base_color: Color::srgba(0.55, 0.6, 0.72, 0.55), alpha_mode: AlphaMode::Blend, perceptual_roughness: 0.9, double_sided: true, cull_mode: None, ..default() });
    let mud_print = mats.add(StandardMaterial { base_color: Color::srgba(0.16, 0.11, 0.07, 0.6), alpha_mode: AlphaMode::Blend, perceptual_roughness: 0.3, double_sided: true, cull_mode: None, ..default() });
    for i in 0..PRINTS {
        commands.spawn((Print(i), Mesh3d(sole.clone()), MeshMaterial3d(snow_print.clone()), Transform::from_scale(Vec3::ZERO), bevy::light::NotShadowCaster, DespawnOnExit(AppState::Battle)));
    }
    let leaf = meshes.add(Rectangle::new(0.09, 0.06));
    let leaf_mats: Vec<_> = [(150, 92, 40), (176, 120, 46), (110, 120, 50), (128, 70, 36)]
        .iter()
        .map(|&(r, g, b)| mats.add(StandardMaterial { base_color: Color::srgb_u8(r, g, b), double_sided: true, cull_mode: None, ..default() }))
        .collect();
    for i in 0..LEAVES {
        commands.spawn((Leaf(i), Mesh3d(leaf.clone()), MeshMaterial3d(leaf_mats[i as usize % leaf_mats.len()].clone()), Transform::from_scale(Vec3::ZERO), DespawnOnExit(AppState::Battle)));
    }
    let bolt_meshes: Vec<_> = (0..4).map(|k| meshes.add(bolt(7 + k * 13))).collect();
    let bolt_mat = mats.add(StandardMaterial { base_color: Color::WHITE, emissive: LinearRgba::rgb(40.0, 42.0, 60.0), unlit: true, ..default() });
    commands.spawn((Bolt, Mesh3d(bolt_meshes[0].clone()), MeshMaterial3d(bolt_mat), Transform::from_scale(Vec3::ZERO), bevy::light::NotShadowCaster, DespawnOnExit(AppState::Battle)));
    commands.insert_resource(FxKit { snow_print, mud_print, bolt_meshes, next_print: 0 });
}

fn cam_pos(cam: &Query<&GlobalTransform, With<Camera3d>>) -> Option<GlobalTransform> {
    cam.single().ok().copied()
}

fn close(rig: &CamRig) -> bool {
    rig.dist < crate::bands::FIGURES_MAX_M
}

/// Rain rings opening on the ground in front of the camera.
fn splash(
    s: Res<SimRes>,
    time: Res<Time>,
    rig: Res<CamRig>,
    origin: Res<Origin>,
    cam: Query<&GlobalTransform, With<Camera3d>>,
    mut q: Query<(&Splash, &mut Transform)>,
) {
    let sky = s.sim.weather.sky;
    let shown = match sky {
        Sky::Rain => SPLASHES * 3 / 5,
        Sky::Storm => SPLASHES,
        _ => 0,
    };
    let shown = if close(&rig) && s.sim.weather.temp_c.to_num::<f32>() > 1.0 { shown } else { 0 };
    let Some(cam) = cam_pos(&cam) else { return };
    let centre = cam.translation() + cam.forward() * 22.0;
    let t = time.elapsed_secs();
    let w = &s.sim.world;
    for (sp, mut tr) in &mut q {
        if sp.0 >= shown {
            tr.set_if_neq(Transform::from_scale(Vec3::ZERO));
            continue;
        }
        // Each ring lives 0.35 s, then opens again somewhere new.
        let life = 0.35;
        let ph = t / life + hash(sp.0, 9);
        let round = ph.floor() as u32;
        let age = ph.fract();
        let x = centre.x + (hash(sp.0, round * 2) - 0.5) * 50.0;
        let z = centre.z + (hash(sp.0, round * 2 + 1) - 0.5) * 50.0;
        let (wx, wy) = crate::from3(&origin, Vec3::new(x, 0.0, z));
        let h = w.height_f32(wx, wy);
        if h < 0.3 {
            tr.set_if_neq(Transform::from_scale(Vec3::ZERO));
            continue;
        }
        let r = 0.04 + 0.22 * age;
        *tr = Transform::from_xyz(x, h + 0.04, z).with_scale(Vec3::new(r, 1.0, r));
    }
}

/// Breath smoking in the cold, from the men and horses near the camera.
fn breath(
    s: Res<SimRes>,
    time: Res<Time>,
    rig: Res<CamRig>,
    origin: Res<Origin>,
    cam: Query<&GlobalTransform, With<Camera3d>>,
    clouds: Res<crate::clouds::SkyState>,
    mut q: Query<(&mut Puff, &mut Transform)>,
    mut seed: Local<u32>,
) {
    let sim = &s.sim;
    let temp: f32 = sim.weather.temp_c.to_num();
    let t = time.elapsed_secs();
    let life = 1.8;
    // Colder, more of it.
    let rate = if close(&rig) && temp < 5.0 { ((5.0 - temp) / 10.0).clamp(0.15, 1.0) * 90.0 } else { 0.0 };
    let Some(cam) = cam_pos(&cam) else { return };
    let (cx, cy) = crate::from3(&origin, cam.translation() + cam.forward() * rig.dist * 0.9);
    let near = Vec2::new(cx, cy);
    let mut want = (rate * time.delta_secs()).ceil() as u32;
    let n = sim.soldiers.pos.len() as u32;
    let wind = clouds.wind;
    for (mut p, mut tr) in &mut q {
        let age = t - p.born;
        if age < life {
            let k = age / life;
            let grow = 0.04 + 0.22 * k;
            let fade = 1.0 - k * k;
            tr.translation = p.at + p.drift * age + Vec3::Y * 0.25 * age;
            tr.scale = Vec3::new(grow, grow * 0.7, grow) * fade.max(0.0);
            continue;
        }
        tr.scale = Vec3::ZERO;
        if want == 0 || n == 0 {
            continue;
        }
        // Find a man near the camera, standing in the ranks.
        for _ in 0..12 {
            *seed = seed.wrapping_add(1);
            let k = (hash(*seed, 3) * n as f32) as usize % n as usize;
            let b = &sim.bns[sim.soldiers.bn[k] as usize];
            if sim.soldiers.state[k] != SoldierState::Ok || b.aggregated {
                continue;
            }
            let (x, y) = sim.soldiers.pos[k].to_f32();
            if Vec2::new(x, y).distance(near) > rig.dist.max(60.0) * 1.2 {
                continue;
            }
            let (fx, fy) = sim.soldiers.facing[k].to_f32();
            let horse = b.kind == rl_sim::Arm::Cavalry;
            let (ahead, up) = if horse { (1.3, 1.65) } else { (0.22, 1.5) };
            let (hx, hy) = (x + fx * ahead, y + fy * ahead);
            p.at = crate::to3(&origin, hx, hy, sim.world.height_f32(x, y) + up);
            p.drift = Vec3::new(fx * 0.25 + wind.x * 0.15, 0.0, -fy * 0.25 - wind.y * 0.15);
            p.born = t;
            want -= 1;
            break;
        }
    }
}

/// Footprints in snow and mud where the men walk.
fn prints(
    s: Res<SimRes>,
    rig: Res<CamRig>,
    origin: Res<Origin>,
    mut kit: ResMut<FxKit>,
    mut q: Query<(&Print, &mut Transform, &mut MeshMaterial3d<StandardMaterial>)>,
    mut seed: Local<u32>,
    mut last: Local<Option<bool>>,
) {
    let sim = &s.sim;
    let w = &sim.weather;
    let snow = w.snow_cm.to_num::<f32>() > 0.5;
    let mud = !snow && w.mud.to_num::<f32>() > 0.45;
    // Clear the prints when the ground changes between snow and mud.
    let kind = (snow || mud).then_some(snow);
    if *last != kind {
        *last = kind;
        let mat = if snow { kit.snow_print.clone() } else { kit.mud_print.clone() };
        for (_, mut tr, mut m) in &mut q {
            *tr = Transform::from_scale(Vec3::ZERO);
            m.0 = mat.clone();
        }
    }
    if kind.is_none() || s.paused || !close(&rig) {
        return;
    }
    // Drop a pair of prints for a few walking men each frame.
    let n = sim.soldiers.pos.len();
    if n == 0 {
        return;
    }
    let mut drops: Vec<(Vec3, Quat)> = Vec::new();
    for _ in 0..240 {
        *seed = seed.wrapping_add(1);
        let k = (hash(*seed, 5) * n as f32) as usize % n;
        if sim.soldiers.state[k] != SoldierState::Ok || sim.bns[sim.soldiers.bn[k] as usize].aggregated {
            continue;
        }
        let (bx, by) = sim.soldiers.pos[k].to_f32();
        let (ax, ay) = s.prev.get(k).unwrap_or(&sim.soldiers.pos[k]).to_f32();
        let step = Vec2::new(bx - ax, by - ay);
        if step.length() < 0.05 {
            continue;
        }
        let dir = step.normalize();
        if Vec2::new(bx, by).distance(rig.focus) > rig.dist.max(80.0) * 1.5 {
            continue;
        }
        let rot = Transform::IDENTITY.looking_to(Vec3::new(dir.x, 0.0, -dir.y), Vec3::Y).rotation;
        let side = Vec2::new(dir.y, -dir.x) * 0.11;
        for (j, o) in [side, -side].into_iter().enumerate() {
            let p = Vec2::new(bx, by) + o - dir * 0.35 * j as f32;
            let h = sim.world.height_f32(p.x, p.y) + 0.035;
            drops.push((crate::to3(&origin, p.x, p.y, h), rot));
        }
        if drops.len() >= 40 {
            break;
        }
    }
    if drops.is_empty() {
        return;
    }
    let start = kit.next_print;
    let count = drops.len() as u32;
    kit.next_print = (start + count) % PRINTS;
    for (p, mut tr, _) in &mut q {
        let off = (p.0 + PRINTS - start) % PRINTS;
        if off < count {
            let (at, rot) = drops[off as usize];
            *tr = Transform { translation: at, rotation: rot, scale: Vec3::ONE };
        }
    }
}

/// Leaves tumbling across the field in a strong wind.
fn leaves(
    s: Res<SimRes>,
    time: Res<Time>,
    rig: Res<CamRig>,
    clouds: Res<crate::clouds::SkyState>,
    cam: Query<&GlobalTransform, With<Camera3d>>,
    mut q: Query<(&Leaf, &mut Transform)>,
) {
    let sky = s.sim.weather.sky;
    let wind = clouds.wind.length();
    let autumn = (250..340).contains(&s.sim.clock.day_of_year);
    let gusty = sky == Sky::Storm || wind > 4.5 || (autumn && wind > 2.5);
    let snow = s.sim.weather.snow_cm.to_num::<f32>() > 0.5 || sky == Sky::Snow;
    let shown = if gusty && !snow && close(&rig) { LEAVES } else { 0 };
    let Some(cam) = cam_pos(&cam) else { return };
    let centre = cam.translation() + cam.forward() * 18.0;
    let t = time.elapsed_secs();
    let dir = clouds.wind.normalize_or(Vec2::X);
    let speed = 3.0 + wind * 1.2 + if sky == Sky::Storm { 4.0 } else { 0.0 };
    let side = 40.0;
    for (l, mut tr) in &mut q {
        if l.0 >= shown {
            tr.set_if_neq(Transform::from_scale(Vec3::ZERO));
            continue;
        }
        let (a, b, c, ph) = (hash(l.0, 1), hash(l.0, 2), hash(l.0, 3), hash(l.0, 4) * std::f32::consts::TAU);
        let run = t * speed * (0.7 + 0.6 * c);
        let p = Vec3::new(a * side + dir.x * run, 0.0, b * side - dir.y * run);
        let wrap = |v: f32, o: f32| (v - o).rem_euclid(side) + o - side / 2.0;
        let x = wrap(p.x, centre.x);
        let z = wrap(p.z, centre.z);
        let y = centre.y - 6.0 + c * 8.0 + (t * 2.3 + ph).sin() * 1.2;
        *tr = Transform::from_xyz(x, y, z).with_rotation(Quat::from_euler(EulerRot::XYZ, t * 5.0 + ph, t * 3.1 + ph * 2.0, t * 4.3)).with_scale(Vec3::ONE);
    }
}

/// Lightning in a storm: a fork out of the cloud, a flash over the field,
/// and thunder after it, late by the distance.
fn lightning(
    s: Res<SimRes>,
    time: Res<Time>,
    origin: Res<Origin>,
    rig: Res<CamRig>,
    mut storm: ResMut<Storm>,
    kit: Res<FxKit>,
    sounds: Option<Res<crate::sound::Sounds>>,
    sound: Res<crate::sound::SoundState>,
    cam: Query<&GlobalTransform, With<Camera3d>>,
    mut sun: Query<&mut DirectionalLight, With<Sun>>,
    mut bolt: Query<(&mut Transform, &mut Mesh3d), With<Bolt>>,
    mut commands: Commands,
) {
    let t = time.elapsed_secs();
    let storm = &mut *storm;
    let on = s.sim.weather.sky == Sky::Storm;
    if storm.next == 0.0 {
        storm.next = t + 3.0;
    }
    if on && !s.paused && t >= storm.next {
        storm.strikes += 1;
        let k = storm.strikes;
        storm.flash_at = t;
        storm.next = t + 4.0 + hash(k, 1) * 12.0;
        // Strike somewhere 0.6 to 4 km off, in front of the camera more often.
        if let Some(cam) = cam_pos(&cam) {
            let fwd = Vec2::new(cam.forward().x, -cam.forward().z).normalize_or(Vec2::Y);
            let a = (hash(k, 2) - 0.5) * 2.4;
            let dir = Vec2::from_angle(a).rotate(fwd);
            let d = 600.0 + hash(k, 3) * 3400.0;
            let (cx, cy) = crate::from3(&origin, cam.translation());
            let at = Vec2::new(cx, cy) + dir * d;
            let h = s.sim.world.height_f32(at.x, at.y).max(0.0);
            let top = crate::clouds::BASE_M;
            if let Ok((mut tr, mut mesh)) = bolt.single_mut() {
                mesh.0 = kit.bolt_meshes[k as usize % kit.bolt_meshes.len()].clone();
                *tr = Transform::from_translation(crate::to3(&origin, at.x, at.y, h)).with_scale(Vec3::new(top * 0.6, top - h, top * 0.6)).with_rotation(Quat::from_rotation_y(hash(k, 4) * 6.0));
            }
            let dist = crate::to3(&origin, at.x, at.y, h).distance(cam.translation());
            let vol = (1.0 - dist / 6000.0).clamp(0.0, 1.0) * if rig.dist > 2500.0 { 0.4 } else { 0.9 };
            storm.thunder.push((dist / 340.0, vol));
        }
    }
    // Two or three flickers in a quarter second.
    let age = t - storm.flash_at;
    let flash = if storm.strikes > 0 && age < 0.35 {
        let flick = (age * 38.0).sin().abs();
        (1.0 - age / 0.35) * (0.4 + 0.6 * flick)
    } else {
        0.0
    };
    storm.flash = flash;
    if let Ok((mut tr, _)) = bolt.single_mut()
        && flash <= 0.0
        && tr.scale != Vec3::ZERO
    {
        tr.scale = Vec3::ZERO;
    }
    if flash > 0.0 {
        for mut l in &mut sun {
            l.illuminance += flash * 30_000.0;
            l.color = l.color.mix(&Color::srgb(0.85, 0.88, 1.0), flash);
        }
    }
    let dt = time.delta_secs();
    let mut due = Vec::new();
    storm.thunder.retain_mut(|(left, vol)| {
        *left -= dt;
        if *left <= 0.0 {
            due.push(*vol);
            false
        } else {
            true
        }
    });
    if let Some(sounds) = sounds {
        for (i, vol) in due.into_iter().enumerate() {
            crate::sound::play_thunder(&mut commands, &sounds, &sound, storm.strikes as usize + i, vol);
        }
    }
}
