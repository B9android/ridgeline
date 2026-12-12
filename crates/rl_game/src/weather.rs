//! terrain: the sim's weather drawn on the screen. Rain and snow fall around
//! the camera, haze closes in as visibility drops, cloud dims the sun, and
//! the ground shader lays snow and darkens wet earth. Everything here only
//! reads `sim.weather`, so it never touches the deterministic sim.

use crate::{AppState, GameSet, bands::{Ground, GroundMaterial}, camera::CamRig, sim_bridge::SimRes};
use bevy::{pbr::{DistanceFog, FogFalloff}, prelude::*};
use rl_sim::weather::Sky;

pub struct WeatherPlugin;

impl Plugin for WeatherPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(AppState::Battle), setup)
            .add_systems(Update, (ground_and_fog, fall).in_set(GameSet::Present));
    }
}

/// How many drops or flakes are kept falling around the camera.
const DROPS: usize = 2400;
/// Half the side of the box they fall in, metres.
const BOX_M: f32 = 32.0;

#[derive(Component)]
struct Drop(u32);

#[derive(Resource)]
struct DropLook {
    rain_mesh: Handle<Mesh>,
    snow_mesh: Handle<Mesh>,
    hail_mesh: Handle<Mesh>,
    rain: Handle<StandardMaterial>,
    snow: Handle<StandardMaterial>,
    /// Which kind the drops show now: 0 none, 1 rain, 2 snow, 3 hail
    /// (graphics: a storm on a cool day brings hail with the rain).
    kind: u8,
}

/// Share of full sunlight that reaches the ground under this sky.
pub fn sun_share(sky: Sky) -> f32 {
    match sky {
        Sky::Clear => 1.0,
        Sky::Cloudy => 0.7,
        Sky::Overcast => 0.38,
        Sky::Rain => 0.25,
        Sky::Storm => 0.14,
        Sky::Snow => 0.32,
        Sky::Fog => 0.3,
    }
}

fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<StandardMaterial>>) {
    let rain_mesh = meshes.add(Cuboid::new(0.03, 1.3, 0.03));
    let snow_mesh = meshes.add(Cuboid::new(0.07, 0.07, 0.07));
    let rain = mats.add(StandardMaterial {
        base_color: Color::srgba(0.85, 0.88, 0.94, 0.55),
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        ..default()
    });
    let snow = mats.add(StandardMaterial { base_color: Color::srgb(0.96, 0.97, 1.0), unlit: true, ..default() });
    let hail_mesh = meshes.add(Cuboid::new(0.06, 0.09, 0.06));
    for i in 0..DROPS as u32 {
        commands.spawn((
            Drop(i),
            Mesh3d(rain_mesh.clone()),
            MeshMaterial3d(rain.clone()),
            Transform::default(),
            Visibility::Hidden,
            bevy::light::NotShadowCaster,
            DespawnOnExit(AppState::Battle),
        ));
    }
    commands.insert_resource(DropLook { rain_mesh, snow_mesh, hail_mesh, rain, snow, kind: 0 });
}

fn hash(i: u32, k: u32) -> f32 {
    let mut x = i.wrapping_mul(0x9E37_79B9) ^ k.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    (x & 0xFFFF) as f32 / 65536.0
}

/// Rain streaks and snowflakes in a box in front of the camera, wrapped so
/// they never run out. Hidden in the map bands, where they would be noise.
fn fall(
    s: Res<SimRes>,
    time: Res<Time>,
    rig: Res<CamRig>,
    mut look: ResMut<DropLook>,
    cam: Query<&GlobalTransform, With<Camera3d>>,
    mut drops: Query<(&Drop, &mut Transform, &mut Visibility, &mut Mesh3d, &mut MeshMaterial3d<StandardMaterial>)>,
) {
    let w = &s.sim.weather;
    let cool = w.temp_c.to_num::<f32>() < 14.0;
    let kind = match w.sky {
        Sky::Storm if cool => 3,
        Sky::Rain | Sky::Storm => 1,
        Sky::Snow => 2,
        _ => 0,
    };
    let kind = if rig.dist > 2_500.0 { 0 } else { kind };
    let Ok(cam) = cam.single() else { return };
    let changed = kind != look.kind;
    look.kind = kind;
    let shown = match (kind, w.sky) {
        (0, _) => 0,
        (_, Sky::Storm) => DROPS,
        (1, _) => DROPS * 3 / 5,
        _ => DROPS * 4 / 5,
    };
    let centre = cam.translation() + cam.forward() * (BOX_M * 0.6);
    let t = time.elapsed_secs();
    let (speed, drift) = match kind {
        2 => (1.3, 0.6),
        3 => (13.0, 1.5),
        _ => (11.0, 1.5),
    };
    let wind = if w.sky == Sky::Storm { Vec2::new(4.0, 1.5) } else { Vec2::new(drift, 0.3) };
    let side = BOX_M * 2.0;
    for (d, mut tr, mut vis, mut mesh, mut mat) in &mut drops {
        let on = (d.0 as usize) < shown;
        let want = if on { Visibility::Inherited } else { Visibility::Hidden };
        if *vis != want {
            *vis = want;
        }
        if changed && kind != 0 {
            // In a hailstorm one drop in three is a hailstone.
            let hail = kind == 3 && d.0 % 3 == 0;
            mesh.0 = match kind {
                2 => look.snow_mesh.clone(),
                _ if hail => look.hail_mesh.clone(),
                _ => look.rain_mesh.clone(),
            };
            mat.0 = if kind == 2 || hail { look.snow.clone() } else { look.rain.clone() };
        }
        if !on {
            continue;
        }
        let (a, b, c, ph) = (hash(d.0, 1), hash(d.0, 2), hash(d.0, 3), hash(d.0, 4));
        let fall = t * speed * (0.8 + 0.4 * c);
        // Each drop's own place in a box that drifts with the wind and falls.
        let p = Vec3::new(a * side + wind.x * t, -fall + c * side, b * side + wind.y * t);
        let wrap = |v: f32, o: f32| (v - o).rem_euclid(side) + o - BOX_M;
        let mut q = Vec3::new(wrap(p.x, centre.x), wrap(p.y, centre.y), wrap(p.z, centre.z));
        if kind == 2 {
            // Flakes flutter.
            q.x += (t * 1.7 + ph * std::f32::consts::TAU).sin() * 0.35;
            q.z += (t * 1.3 + ph * std::f32::consts::TAU).cos() * 0.35;
        }
        tr.translation = q;
        tr.rotation = if kind == 1 || (kind == 3 && d.0 % 3 != 0) {
            Quat::from_rotation_arc(Vec3::Y, Vec3::new(wind.x, speed, -wind.y).normalize())
        } else {
            Quat::IDENTITY
        };
    }
}

/// Snow cover, wet ground, haze and light from the weather.
fn ground_and_fog(
    mut commands: Commands,
    s: Res<SimRes>,
    ground: Option<Res<Ground>>,
    mut grounds: ResMut<Assets<GroundMaterial>>,
    cams: Query<Entity, With<Camera3d>>,
    mut last: Local<Option<(Sky, i32, i32, i32)>>,
) {
    let w = &s.sim.weather;
    let snow_cm: f32 = w.snow_cm.to_num();
    let mud: f32 = w.mud.to_num();
    let temp: f32 = w.temp_c.to_num();
    let key = (w.sky, (snow_cm * 4.0) as i32, (mud * 50.0) as i32, (temp * 2.0) as i32);
    if *last == Some(key) {
        return;
    }
    *last = Some(key);
    // x: how much of the ground lies under snow, y: wetness, z: the height
    // above which old snow lies on the peaks, w: rain now.
    let cover = (snow_cm / 6.0).clamp(0.0, 1.0);
    let snowline = if cover > 0.0 { -100.0 } else { 560.0 + temp * 28.0 };
    let wet = mud.max(if w.sky.wet() && w.sky != Sky::Snow { 0.5 } else { 0.0 }).clamp(0.0, 1.0);
    let rain = match w.sky {
        Sky::Rain => 0.6,
        Sky::Storm => 1.0,
        _ => 0.0,
    };
    if let Some(g) = ground
        && let Some(mut m) = grounds.get_mut(&g.0)
    {
        m.extension.weather = Vec4::new(cover, wet, snowline, rain);
    }
    let vis: f32 = w.visibility().to_num();
    for e in &cams {
        if vis >= 0.99 {
            commands.entity(e).remove::<DistanceFog>();
            continue;
        }
        let metres = 300.0 + vis * vis * 6_000.0;
        let grey = match w.sky {
            Sky::Snow => Color::srgb(0.82, 0.84, 0.88),
            Sky::Fog => Color::srgb(0.74, 0.76, 0.78),
            Sky::Storm => Color::srgb(0.38, 0.40, 0.44),
            _ => Color::srgb(0.58, 0.61, 0.65),
        };
        commands.entity(e).insert(DistanceFog {
            color: grey,
            directional_light_color: Color::NONE,
            directional_light_exponent: 8.0,
            falloff: FogFalloff::from_visibility_colors(metres, grey, grey),
        });
    }
}
