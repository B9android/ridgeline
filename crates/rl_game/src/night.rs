//! graphics: the night (and the camp by day). Stars come out and the moon rises; every battalion
//! at rest makes its bivouac behind its line, with fires burning, smoke
//! going up, muskets piled and men sitting round the fires, some cooking,
//! some up and dancing; the fires light the ground around them and sparkle
//! across the country from far off. On a warm summer night fireflies drift
//! over the grass. (Windows and door lamps in the towns glow from dusk, in
//! `landmarks.rs`.)
//!
//! Nothing here is in the sim: the camp is drawn from where the battalions
//! stand and whether they are at ease. By day, battalions at ease well back
//! from the enemy keep smaller cooking fires, with two men talking instead
//! of dancing. Render only.

use crate::{
    AppState, GameSet, Origin,
    camera::CamRig,
    meshes::{self, MeshBuilder, rgb},
    sim_bridge::SimRes,
    sky::Daylight,
    units::{FigureMaterial, Gait, Hidable, at_ease},
};
use bevy::{mesh::MeshTag, prelude::*};
use rl_sim::{Arm, Side, weather::Sky};

pub struct NightPlugin;

impl Plugin for NightPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Camp>()
            .add_systems(OnEnter(AppState::Battle), setup)
            .add_systems(Update, (sky_lights, plan_camp, draw_camp, smoke, fireflies).chain().in_set(GameSet::Present).after(crate::sky::update_sun));
    }
}

const FIRES: usize = 180;
const LIGHTS: usize = 20;
const PER_FIRE: usize = 7;
const SMOKE: u32 = 360;
const FLIES: u32 = 240;
const SKY_R: f32 = 15_000.0;

/// How dark it must be for the bivouac fires to be lit.
const FIRE_DUSK: f32 = 0.35;

#[derive(Component)]
struct Stars;
#[derive(Component)]
struct Moon;
#[derive(Component)]
struct Fire(usize);
#[derive(Component)]
struct Flame(usize);
#[derive(Component)]
struct FireLight(usize);
#[derive(Component)]
struct Stack(usize);
#[derive(Component)]
struct Camper {
    fire: usize,
    seat: usize,
}
#[derive(Component)]
struct Smoke(u32);
#[derive(Component)]
struct Fly(u32);

/// The fires burning now: world position, side, battalion, how big.
#[derive(Resource, Default)]
pub struct Camp {
    fires: Vec<(Vec2, Side, u32, f32)>,
    /// Seconds until the plan is made again.
    replan: f32,
}

#[derive(Resource)]
struct NightKit {
    stars: Handle<StandardMaterial>,
    moon: Handle<StandardMaterial>,
    /// Seated and standing campers, by side.
    seated: [Handle<Mesh>; 2],
    standing: [Handle<Mesh>; 2],
}

fn hash(i: u32, k: u32) -> f32 {
    let mut x = i.wrapping_mul(0x9E37_79B9) ^ k.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    (x & 0xFFFF) as f32 / 65536.0
}

/// The star dome: a few thousand specks on the upper sky, crowded along a
/// faint band of the Milky Way. Unit radius, centred on the camera.
fn star_mesh() -> Mesh {
    let mut m = MeshBuilder::default();
    let band = Vec3::new(0.4, 0.3, 0.87).normalize();
    let mut k = 0u32;
    let mut made = 0;
    while made < 2600 && k < 40_000 {
        k += 1;
        let z = hash(k, 1) * 0.97 + 0.03; // above the horizon
        let a = hash(k, 2) * std::f32::consts::TAU;
        let r = (1.0 - z * z).sqrt();
        let d = Vec3::new(r * a.cos(), z, r * a.sin());
        // Keep most stars near the band, some anywhere.
        let near_band = 1.0 - d.dot(band).abs();
        if hash(k, 3) > 0.25 + 0.75 * near_band.powf(6.0) {
            continue;
        }
        made += 1;
        let bright = hash(k, 4).powf(3.0);
        let s = 0.0005 + 0.0014 * bright;
        let up = if d.y.abs() > 0.9 { Vec3::X } else { Vec3::Y };
        let u = d.cross(up).normalize() * s;
        let v = d.cross(u).normalize() * s;
        let warm = hash(k, 5);
        let c = [0.75 + 0.25 * warm, 0.8 + 0.1 * warm, 1.0 - 0.25 * warm, 1.0].map(|x| x * (0.35 + 0.65 * bright));
        m.quad(d - u - v, d + u - v, d + u + v, d - u + v, c);
    }
    m.build()
}

/// The moon's face: a pale disc with darker seas, facing +Z, unit radius.
fn moon_mesh() -> Mesh {
    let mut m = MeshBuilder::default();
    let n = 24;
    for k in 0..n {
        let a0 = k as f32 / n as f32 * std::f32::consts::TAU;
        let a1 = (k + 1) as f32 / n as f32 * std::f32::consts::TAU;
        m.tri(Vec3::ZERO, Vec3::new(a0.cos(), a0.sin(), 0.0), Vec3::new(a1.cos(), a1.sin(), 0.0), [1.0, 0.98, 0.92, 1.0]);
    }
    for (cx, cy, r) in [(-0.3, 0.25, 0.28), (0.2, 0.35, 0.2), (0.1, -0.2, 0.3), (-0.35, -0.3, 0.15)] {
        for k in 0..10 {
            let a0 = k as f32 / 10.0 * std::f32::consts::TAU;
            let a1 = (k + 1) as f32 / 10.0 * std::f32::consts::TAU;
            let p = |a: f32| Vec3::new(cx + a.cos() * r, cy + a.sin() * r * 0.8, 0.01);
            m.tri(Vec3::new(cx, cy, 0.01), p(a0), p(a1), [0.72, 0.72, 0.7, 1.0]);
        }
    }
    m.build()
}

/// A fire: a ring of stones and a crossed stack of logs.
fn hearth_mesh() -> Mesh {
    let mut m = MeshBuilder::default();
    for k in 0..9 {
        let a = k as f32 / 9.0 * std::f32::consts::TAU;
        m.cuboid(&Transform::from_xyz(a.cos() * 0.62, 0.07, a.sin() * 0.62).with_rotation(Quat::from_rotation_y(a)), Vec3::ZERO, Vec3::new(0.12, 0.08, 0.1), rgb(110, 106, 100));
    }
    for k in 0..4 {
        let a = k as f32 / 4.0 * std::f32::consts::PI;
        let t = Transform::from_xyz(0.0, 0.12, 0.0).with_rotation(Quat::from_rotation_y(a) * Quat::from_rotation_z(0.25));
        m.cuboid(&t, Vec3::ZERO, Vec3::new(0.45, 0.05, 0.05), rgb(60, 40, 26));
    }
    // A cook pot on a tripod.
    for k in 0..3 {
        let a = k as f32 / 3.0 * std::f32::consts::TAU;
        let foot = Vec3::new(a.cos() * 0.55, 0.0, a.sin() * 0.55);
        let top = Vec3::new(0.0, 1.05, 0.0);
        let rot = Quat::from_rotation_arc(Vec3::Y, (top - foot).normalize());
        m.cuboid(&Transform::from_translation((foot + top) / 2.0).with_rotation(rot), Vec3::ZERO, Vec3::new(0.02, foot.distance(top) / 2.0, 0.02), rgb(70, 52, 36));
    }
    m.cuboid(&Transform::IDENTITY, Vec3::new(0.0, 0.62, 0.0), Vec3::new(0.16, 0.13, 0.16), rgb(36, 34, 32));
    m.build()
}

/// Flames: three tongues, unit high.
fn flame_mesh() -> Mesh {
    let mut m = MeshBuilder::default();
    m.cone(Vec3::new(0.0, 0.0, 0.0), 0.3, 1.0, 5, 0.0, [1.0, 0.55, 0.15, 1.0]);
    m.cone(Vec3::new(0.15, 0.0, 0.05), 0.18, 0.7, 5, 0.6, [1.0, 0.75, 0.3, 1.0]);
    m.cone(Vec3::new(-0.12, 0.0, -0.1), 0.17, 0.6, 5, 1.1, [1.0, 0.45, 0.1, 1.0]);
    m.build()
}

/// Muskets piled: three, butts out, muzzles locked together.
fn stack_mesh() -> Mesh {
    let mut m = MeshBuilder::default();
    for k in 0..3 {
        let a = k as f32 / 3.0 * std::f32::consts::TAU;
        let foot = Vec3::new(a.cos() * 0.45, 0.0, a.sin() * 0.45);
        let top = Vec3::new(0.0, 1.55, 0.0);
        let rot = Quat::from_rotation_arc(Vec3::Y, (top - foot).normalize());
        let mid = (foot + top) / 2.0;
        m.cuboid(&Transform::from_translation(mid).with_rotation(rot), Vec3::ZERO, Vec3::new(0.025, foot.distance(top) / 2.0, 0.03), rgb(110, 70, 38));
        m.cuboid(&Transform::from_translation(top + (top - foot).normalize() * 0.15).with_rotation(rot), Vec3::ZERO, Vec3::new(0.008, 0.18, 0.008), rgb(170, 170, 176));
    }
    m.build()
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut figs: ResMut<Assets<FigureMaterial>>,
) {
    let stars = mats.add(StandardMaterial { base_color: Color::srgba(1.0, 1.0, 1.0, 0.0), emissive: LinearRgba::BLACK, unlit: true, alpha_mode: AlphaMode::Add, fog_enabled: false, double_sided: true, cull_mode: None, ..default() });
    commands.spawn((Stars, Mesh3d(meshes.add(star_mesh())), MeshMaterial3d(stars.clone()), Transform::from_scale(Vec3::splat(SKY_R)), Visibility::Hidden, bevy::light::NotShadowCaster, bevy::light::NotShadowReceiver, DespawnOnExit(AppState::Battle)));
    let moon = mats.add(StandardMaterial { base_color: Color::srgba(1.0, 1.0, 1.0, 0.0), unlit: true, alpha_mode: AlphaMode::Add, fog_enabled: false, double_sided: true, cull_mode: None, ..default() });
    commands.spawn((Moon, Mesh3d(meshes.add(moon_mesh())), MeshMaterial3d(moon.clone()), Transform::from_scale(Vec3::ZERO), Visibility::Hidden, bevy::light::NotShadowCaster, bevy::light::NotShadowReceiver, DespawnOnExit(AppState::Battle)));

    let enamel = mats.add(StandardMaterial { base_color: Color::WHITE, perceptual_roughness: 0.6, double_sided: true, cull_mode: None, ..default() });
    let flame = mats.add(StandardMaterial { base_color: Color::WHITE, emissive: LinearRgba::rgb(1.0, 0.45, 0.12) * 60_000.0, unlit: true, ..default() });
    let hearth = meshes.add(hearth_mesh());
    let flame_m = meshes.add(flame_mesh());
    let stack = meshes.add(stack_mesh());
    for i in 0..FIRES {
        commands.spawn((Fire(i), Mesh3d(hearth.clone()), MeshMaterial3d(enamel.clone()), Transform::from_scale(Vec3::ZERO), DespawnOnExit(AppState::Battle)));
        commands.spawn((Flame(i), Mesh3d(flame_m.clone()), MeshMaterial3d(flame.clone()), Transform::from_scale(Vec3::ZERO), bevy::light::NotShadowCaster, DespawnOnExit(AppState::Battle)));
        commands.spawn((Stack(i), Mesh3d(stack.clone()), MeshMaterial3d(enamel.clone()), Transform::from_scale(Vec3::ZERO), Hidable, DespawnOnExit(AppState::Battle)));
    }
    for i in 0..LIGHTS {
        commands.spawn((
            FireLight(i),
            PointLight { color: Color::srgb(1.0, 0.62, 0.3), intensity: 0.0, range: 28.0, radius: 0.3, shadow_maps_enabled: false, ..default() },
            Transform::default(),
            DespawnOnExit(AppState::Battle),
        ));
    }
    let paint = [meshes::Uniform::french_line(), meshes::Uniform::british_line()];
    let seated = [meshes.add(meshes::camp_man(&paint[0], true)), meshes.add(meshes::camp_man(&paint[1], true))];
    let standing = [meshes.add(meshes::camp_man(&paint[0], false)), meshes.add(meshes::camp_man(&paint[1], false))];
    let base = StandardMaterial { base_color: Color::WHITE, perceptual_roughness: 0.38, reflectance: 0.55, double_sided: true, cull_mode: None, ..default() };
    let fig = figs.add(FigureMaterial { base, extension: Gait { gait: Vec4::new(0.45, 0.05, 0.0, 0.0), ..default() } });
    for fire in 0..FIRES {
        for seat in 0..PER_FIRE {
            commands.spawn((Camper { fire, seat }, Mesh3d(seated[0].clone()), MeshMaterial3d(fig.clone()), MeshTag::new(0), Transform::from_scale(Vec3::ZERO), Hidable, DespawnOnExit(AppState::Battle)));
        }
    }
    let smoke = mats.add(StandardMaterial { base_color: Color::srgba(0.5, 0.5, 0.52, 0.22), alpha_mode: AlphaMode::Blend, perceptual_roughness: 1.0, ..default() });
    let mut puff = MeshBuilder::default();
    puff.blob(Vec3::ZERO, Vec3::ONE, 0.0, [1.0; 4]);
    let puff = meshes.add(puff.build());
    for k in 0..SMOKE {
        commands.spawn((Smoke(k), Mesh3d(puff.clone()), MeshMaterial3d(smoke.clone()), Transform::from_scale(Vec3::ZERO), bevy::light::NotShadowCaster, DespawnOnExit(AppState::Battle)));
    }
    let fly = mats.add(StandardMaterial { base_color: Color::WHITE, emissive: LinearRgba::rgb(0.75, 1.0, 0.25) * 25_000.0, unlit: true, ..default() });
    let fly_m = meshes.add(Sphere::new(0.035).mesh().ico(1).unwrap());
    for k in 0..FLIES {
        commands.spawn((Fly(k), Mesh3d(fly_m.clone()), MeshMaterial3d(fly.clone()), Transform::from_scale(Vec3::ZERO), bevy::light::NotShadowCaster, DespawnOnExit(AppState::Battle)));
    }
    commands.insert_resource(NightKit { stars, moon, seated, standing });
}

/// How clear the night sky is: stars and moon hide behind cloud.
fn clear_sky(sky: Sky) -> f32 {
    match sky {
        Sky::Clear => 1.0,
        Sky::Cloudy => 0.55,
        Sky::Fog => 0.15,
        _ => 0.0,
    }
}

/// Stars and the moon, faded in with the dark.
fn sky_lights(
    s: Res<SimRes>,
    day: Res<Daylight>,
    rig: Res<CamRig>,
    kit: Res<NightKit>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    cam: Query<&GlobalTransform, With<Camera3d>>,
    sun: Query<&Transform, (With<crate::sky::Sun>, Without<Stars>, Without<Moon>)>,
    mut stars: Query<(&mut Transform, &mut Visibility), (With<Stars>, Without<Moon>)>,
    mut moon: Query<(&mut Transform, &mut Visibility), (With<Moon>, Without<Stars>)>,
    mut last: Local<f32>,
) {
    let Ok(cam) = cam.single() else { return };
    let map = crate::bands::map_blend(&rig);
    let dark = smooth(0.55, 0.95, day.dusk) * clear_sky(s.sim.weather.sky) * (1.0 - map);
    if (dark - *last).abs() > 0.01 {
        *last = dark;
        if let Some(mut m) = mats.get_mut(&kit.stars) {
            m.base_color = Color::srgba(1.0, 1.0, 1.0, dark);
            m.emissive = LinearRgba::rgb(1.0, 1.0, 1.0) * 6_000.0 * dark;
        }
        if let Some(mut m) = mats.get_mut(&kit.moon) {
            m.emissive = LinearRgba::rgb(1.0, 0.97, 0.88) * 9_000.0 * dark;
        }
    }
    let vis = if dark > 0.0 { Visibility::Inherited } else { Visibility::Hidden };
    let at = cam.translation();
    if let Ok((mut tr, mut v)) = stars.single_mut() {
        v.set_if_neq(vis);
        // The sky turns slowly with the hours.
        let turn = (s.sim.time_of_day_s() as f32 / 86_400.0) * std::f32::consts::TAU;
        *tr = Transform::from_translation(at).with_rotation(Quat::from_rotation_y(turn)).with_scale(Vec3::splat(SKY_R));
    }
    if let Ok((mut tr, mut v)) = moon.single_mut() {
        v.set_if_neq(vis);
        // Where the stylised moonlight comes from (sky.rs puts it there).
        let d = sun.single().map(|t| t.translation.normalize_or(Vec3::Y)).unwrap_or(Vec3::Y);
        let d = if d.y < 0.0 { Vec3::new(-d.x, 0.6, -d.z).normalize() } else { d };
        let p = at + d * SKY_R * 0.9;
        let size = SKY_R * 0.9 * 0.016;
        *tr = Transform::from_translation(p).looking_at(at, Vec3::Y).with_scale(Vec3::splat(size));
        // looking_at points -Z at the camera; the face is drawn on +Z.
        tr.rotate_local_y(std::f32::consts::PI);
    }
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Decide where the fires burn: behind every battalion of foot or horse at
/// rest, after dark, one to a company or so. Made again every few seconds.
fn plan_camp(s: Res<SimRes>, day: Res<Daylight>, time: Res<Time>, mut camp: ResMut<Camp>) {
    camp.replan -= time.delta_secs();
    if camp.replan > 0.0 {
        return;
    }
    camp.replan = 3.0;
    camp.fires.clear();
    let sim = &s.sim;
    let wet = matches!(sim.weather.sky, Sky::Rain | Sky::Storm);
    if wet {
        return;
    }
    // By day only a battalion well back from the enemy cooks and rests; at
    // night every quiet battalion makes its bivouac.
    let night = day.dusk >= FIRE_DUSK;
    for b in &sim.bns {
        if b.alive < 40 || b.kind == Arm::Artillery || b.dest.is_some() || b.changing.is_some() || !at_ease(sim, b) {
            continue;
        }
        if !night {
            let far = sim.bns.iter().filter(|e| e.side != b.side && e.alive > 0).all(|e| (e.pos - b.pos).len() > rl_core::fxi(1_500));
            if !far || b.id % 2 == 1 {
                continue;
            }
        }
        let (fx, fy) = b.facing.to_f32();
        let facing = Vec2::new(fx, fy).normalize_or(Vec2::Y);
        let right = Vec2::new(facing.y, -facing.x);
        let (bx, by) = b.pos.to_f32();
        let front: f32 = b.slots.line_frontage().to_num();
        let n = (b.alive as f32 / if night { 110.0 } else { 240.0 }).round().clamp(1.0, 6.0) as usize;
        let back = if b.kind == Arm::Cavalry { 16.0 } else { 22.0 };
        for k in 0..n {
            let along = (k as f32 + 0.5) / n as f32 - 0.5;
            let jitter = Vec2::new(hash(b.id, k as u32) - 0.5, hash(b.id, k as u32 + 50) - 0.5) * 3.0;
            let p = Vec2::new(bx, by) + right * along * front.min(120.0) * 0.85 - facing * back + jitter;
            let size = (0.8 + 0.5 * hash(b.id, k as u32 + 100)) * if night { 1.0 } else { 0.6 };
            camp.fires.push((p, b.side, b.id, size));
            if camp.fires.len() >= FIRES {
                return;
            }
        }
    }
}

/// Place the fires, flames, lights, piled arms and the men round them.
fn draw_camp(
    s: Res<SimRes>,
    time: Res<Time>,
    rig: Res<CamRig>,
    origin: Res<Origin>,
    camp: Res<Camp>,
    day: Res<Daylight>,
    kit: Res<NightKit>,
    mut q: ParamSet<(
        Query<(&Fire, &mut Transform)>,
        Query<(&Flame, &mut Transform)>,
        Query<(&Stack, &mut Transform)>,
        Query<(&FireLight, &mut Transform, &mut PointLight)>,
        Query<(&Camper, &mut Transform, &mut Mesh3d, &mut MeshTag)>,
    )>,
) {
    let w = &s.sim.world;
    let t = time.elapsed_secs();
    let map = crate::bands::map_blend(&rig);
    let fires = if map > 0.6 { &[][..] } else { &camp.fires[..] };
    let at = |i: usize| fires.get(i).map(|f| (crate::to3(&origin, f.0.x, f.0.y, w.height_f32(f.0.x, f.0.y)), f));
    // Far off, a fire is a spark: draw it bigger so it still reads.
    let far = (rig.dist / 400.0).clamp(1.0, 6.0);
    for (f, mut tr) in &mut q.p0() {
        match at(f.0) {
            Some((p, _)) => {
                tr.set_if_neq(Transform::from_translation(p).with_scale(Vec3::ONE));
            }
            None => {
                tr.set_if_neq(Transform::from_scale(Vec3::ZERO));
            }
        }
    }
    for (f, mut tr) in &mut q.p1() {
        match at(f.0) {
            Some((p, info)) => {
                let flick = 0.85 + 0.15 * (t * 11.0 + f.0 as f32).sin() * (t * 7.3 + f.0 as f32 * 1.7).sin();
                let h = info.3 * flick * far;
                *tr = Transform::from_translation(p + Vec3::Y * 0.05).with_rotation(Quat::from_rotation_y(t * 0.7 + f.0 as f32)).with_scale(Vec3::new(far * info.3, h, far * info.3));
            }
            None => {
                tr.set_if_neq(Transform::from_scale(Vec3::ZERO));
            }
        }
    }
    for (f, mut tr) in &mut q.p2() {
        match at(f.0) {
            Some((_, info)) => {
                let o = Vec2::new(2.6, 1.4).rotate(Vec2::from_angle(info.2 as f32));
                let p = info.0 + o;
                tr.set_if_neq(Transform::from_translation(crate::to3(&origin, p.x, p.y, w.height_f32(p.x, p.y))));
            }
            None => {
                tr.set_if_neq(Transform::from_scale(Vec3::ZERO));
            }
        }
    }
    // The fires nearest the camera light the ground around them.
    let mut near: Vec<usize> = (0..fires.len()).collect();
    near.sort_by(|&a, &b| fires[a].0.distance(rig.focus).total_cmp(&fires[b].0.distance(rig.focus)));
    for (l, mut tr, mut light) in &mut q.p3() {
        match near.get(l.0).and_then(|&i| at(i).map(|a| (i, a))) {
            Some((i, (p, info))) => {
                tr.translation = p + Vec3::Y * 0.8;
                let flick = 0.8 + 0.2 * (t * 13.0 + i as f32).sin() * (t * 5.1 + i as f32 * 2.3).sin();
                light.intensity = 260_000.0 * info.3 * flick * day.dusk;
            }
            None => light.intensity = 0.0,
        }
    }
    for (c, mut tr, mut mesh, mut tag) in &mut q.p4() {
        let Some((p, info)) = at(c.fire) else {
            tr.set_if_neq(Transform::from_scale(Vec3::ZERO));
            continue;
        };
        let side = info.1.idx();
        let seed = hash(info.2, (c.fire * 16 + c.seat) as u32);
        // Round the fire, facing in, one standing at the pot. At night, at
        // every third fire two are up dancing while the rest clap along; by
        // day two stand talking a little way off.
        let a = (c.seat as f32 + seed * 0.4) / PER_FIRE as f32 * std::f32::consts::TAU;
        let up = c.fire % 3 == 0 && c.seat >= PER_FIRE - 2;
        let dancing = up && day.dusk >= FIRE_DUSK;
        let cook = c.seat == 0;
        let r = if up { 2.9 } else if cook { 0.95 } else { 1.7 + 0.3 * seed };
        let off = Vec3::new(a.cos() * r, 0.0, a.sin() * r);
        let want = if up || cook { &kit.standing[side] } else { &kit.seated[side] };
        if mesh.0 != *want {
            mesh.0 = want.clone();
        }
        let tagbits = ((info.2 * 31 + c.seat as u32) & 0xffff) | if dancing { 1 << 22 } else { 0 } | crate::units::TAG_FOLK | crate::units::TAG_EASE;
        tag.set_if_neq(MeshTag::new(tagbits));
        let q = p + off;
        let (wx, wy) = crate::from3(&origin, q);
        let h = w.height_f32(wx, wy);
        // The talkers by day face each other, not the fire.
        let other = if c.seat == PER_FIRE - 1 { PER_FIRE - 2 } else { PER_FIRE - 1 };
        let ao = other as f32 / PER_FIRE as f32 * std::f32::consts::TAU;
        let look = if up && !dancing { p + Vec3::new(ao.cos() * 2.9, 0.0, ao.sin() * 2.9) } else { p };
        let face = Transform::from_translation(Vec3::new(q.x, h, q.z)).looking_at(Vec3::new(look.x, h, look.z), Vec3::Y);
        *tr = face;
    }
}

/// Smoke going up from the fires nearest the camera and leaning downwind.
fn smoke(
    time: Res<Time>,
    rig: Res<CamRig>,
    origin: Res<Origin>,
    s: Res<SimRes>,
    camp: Res<Camp>,
    clouds: Res<crate::clouds::SkyState>,
    mut q: Query<(&Smoke, &mut Transform)>,
) {
    let t = time.elapsed_secs();
    let map = crate::bands::map_blend(&rig);
    let n = if map > 0.6 { 0 } else { camp.fires.len().min(60) };
    let life = 9.0;
    let wind = clouds.wind;
    let mut near: Vec<usize> = (0..camp.fires.len()).collect();
    near.sort_by(|&a, &b| camp.fires[a].0.distance(rig.focus).total_cmp(&camp.fires[b].0.distance(rig.focus)));
    for (sm, mut tr) in &mut q {
        if n == 0 {
            tr.set_if_neq(Transform::from_scale(Vec3::ZERO));
            continue;
        }
        let fire = &camp.fires[near[sm.0 as usize % n]];
        let age = (t / life + hash(sm.0, 1)).fract();
        let k = age * life;
        let h = s.sim.world.height_f32(fire.0.x, fire.0.y);
        let base = crate::to3(&origin, fire.0.x, fire.0.y, h);
        let rise = Vec3::new(wind.x * 0.5 * k, 1.0 + 1.1 * k, -wind.y * 0.5 * k);
        let wobble = Vec3::new((t * 0.7 + sm.0 as f32).sin(), 0.0, (t * 0.5 + sm.0 as f32 * 1.3).cos()) * 0.3 * age;
        let size = (0.25 + 1.6 * age) * fire.3 * (1.0 - age * age).max(0.0).sqrt();
        *tr = Transform::from_translation(base + rise + wobble).with_scale(Vec3::splat(size));
    }
}

/// Fireflies on a warm, dry summer night.
fn fireflies(
    s: Res<SimRes>,
    time: Res<Time>,
    day: Res<Daylight>,
    rig: Res<CamRig>,
    origin: Res<Origin>,
    mut q: Query<(&Fly, &mut Transform)>,
) {
    let sim = &s.sim;
    let summer = (150..245).contains(&sim.clock.day_of_year);
    let warm = sim.weather.temp_c.to_num::<f32>() > 12.0;
    let dry = matches!(sim.weather.sky, Sky::Clear | Sky::Cloudy);
    let on = summer && warm && dry && day.dusk > 0.7 && rig.dist < 260.0;
    let t = time.elapsed_secs();
    let span = 90.0;
    for (f, mut tr) in &mut q {
        if !on {
            tr.set_if_neq(Transform::from_scale(Vec3::ZERO));
            continue;
        }
        let (a, b, c) = (hash(f.0, 1), hash(f.0, 2), hash(f.0, 3));
        // Each wanders slowly about its own spot near the focus.
        let home = rig.focus + Vec2::new(a - 0.5, b - 0.5) * span;
        let p = home + Vec2::new((t * 0.31 + c * 9.0).sin() * 3.0, (t * 0.23 + a * 7.0).cos() * 3.0);
        let h = sim.world.height_f32(p.x, p.y);
        if h < 0.3 {
            tr.set_if_neq(Transform::from_scale(Vec3::ZERO));
            continue;
        }
        let y = h + 0.5 + 1.6 * c + (t * 0.9 + b * 5.0).sin() * 0.3;
        // Glow for a second or two, then dark for a while.
        let blink = ((t * 0.45 + c * 13.0).sin() * 0.5 + 0.5).powf(6.0);
        let size = if blink > 0.08 { 0.5 + blink } else { 0.0 };
        *tr = Transform::from_translation(crate::to3(&origin, p.x, p.y, y)).with_scale(Vec3::splat(size));
    }
}
