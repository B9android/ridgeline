//! The miniature camera: an orbit rig around a focus point on the ground,
//! with tilt-shift depth of field whose aperture scales with distance so the
//! model-table look holds at every zoom. Also owns ground picking.

use crate::{AppState, GameSet, Launch, Origin, from3, sim_bridge::SimRes, to3};
use bevy::{
    camera::Exposure,
    core_pipeline::{prepass::DepthPrepass, tonemapping::Tonemapping},
    input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll},
    light::AtmosphereEnvironmentMapLight,
    pbr::AtmosphereSettings,
    post_process::{
        bloom::Bloom,
        dof::{DepthOfField, DepthOfFieldMode},
    },
    prelude::*,
};
use rl_world::World;

pub struct CameraPlugin;

impl Plugin for CameraPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(AppState::Loading), spawn_loading_screen)
            .add_systems(OnEnter(AppState::Battle), setup)
            .add_systems(Update, (camera_control, fade_in).in_set(GameSet::Present));
    }
}

#[derive(Resource)]
pub struct CamRig {
    /// Focus point, world metres.
    pub focus: Vec2,
    pub yaw: f32,
    pub pitch: f32,
    pub dist: f32,
    pub dof: bool,
    /// polish: where the wheel and the keys want the camera; the rig eases
    /// toward these so the view glides instead of jumping.
    pub want_dist: f32,
    pub want_yaw: f32,
    pub want_pitch: f32,
    /// polish: the ground point under the cursor when the wheel last turned;
    /// zooming keeps it under the cursor.
    pub zoom_anchor: Option<Vec2>,
    /// polish: keyboard pan velocity (world m/s), eased for weight.
    pub pan_vel: Vec2,
}

impl CamRig {
    pub fn new(focus: Vec2, yaw: f32, pitch: f32, dist: f32) -> CamRig {
        CamRig { focus, yaw, pitch, dist, dof: true, want_dist: dist, want_yaw: yaw, want_pitch: pitch, zoom_anchor: None, pan_vel: Vec2::ZERO }
    }
}

fn spawn_loading_screen(mut commands: Commands) {
    commands.spawn((Camera2d, DespawnOnExit(AppState::Loading)));
    commands.spawn((
        DespawnOnExit(AppState::Loading),
        Text::new("Surveying the island..."),
        TextFont { font_size: bevy::text::FontSize::Px(22.0), ..default() },
        TextColor(Color::srgb(0.95, 0.92, 0.84)),
        Node { position_type: PositionType::Absolute, bottom: px(40), left: px(40), ..default() },
    ));
}

/// Where the camera first looks, world metres: one battalion (the centre
/// French one by default), or the point `--look x,y` names.
pub fn initial_focus(launch: &Launch, sim: &rl_sim::Sim) -> Vec2 {
    let (bx, by) = sim.bns[launch.focus_bn.min(sim.bns.len() - 1)].pos.to_f32();
    // The training ground: between the unit and its marker (or the dummies,
    // or the other unit), so both are in the picture.
    let drill = sim.training.as_ref().and_then(|t| t.goal.or_else(|| sim.bns.get(1).map(|b| b.pos))).map(|g| {
        let (gx, gy) = g.to_f32();
        Vec2::new(bx + gx, by + gy) / 2.0
    });
    launch.look.or(drill).unwrap_or(Vec2::new(bx, by))
}

/// polish: a veil over the first moments on the field, while the sky,
/// exposure and shadows settle (they show black, then grey, for a few
/// frames), lifted as a slow fade from the loading screen's black.
#[derive(Component, Default)]
struct Veil {
    frames: u32,
    age: f32,
}

const VEIL_HOLD_FRAMES: u32 = 12;
const VEIL_FADE_S: f32 = 0.9;

fn fade_in(mut commands: Commands, time: Res<Time<Real>>, mut veils: Query<(Entity, &mut Veil, &mut BackgroundColor)>) {
    for (e, mut v, mut bg) in &mut veils {
        v.frames += 1;
        if v.frames <= VEIL_HOLD_FRAMES {
            continue;
        }
        v.age += time.delta_secs().min(0.05);
        let k = (v.age / VEIL_FADE_S).clamp(0.0, 1.0);
        bg.0 = Color::BLACK.with_alpha(1.0 - k * k * (3.0 - 2.0 * k));
        if k >= 1.0 {
            commands.entity(e).despawn();
        }
    }
}

fn setup(mut commands: Commands, launch: Res<Launch>, s: Res<SimRes>) {
    // Screenshots and benches want the field at once.
    if launch.screenshot.is_none() && launch.bench_frames == 0 {
        commands.spawn((
            Node { position_type: PositionType::Absolute, width: percent(100), height: percent(100), ..default() },
            BackgroundColor(Color::BLACK),
            GlobalZIndex(1000),
            Pickable::IGNORE,
            Veil::default(),
            Name::new("veil"),
        ));
    }
    let sim = &s.sim;
    let (_, dir) = sim.world.battle_site();
    // The training ground: look the way the first unit faces.
    let dir = if sim.training.is_some() { sim.bns[0].facing } else { dir };
    let (dx, dy) = dir.to_f32();
    // Frame the focus from its flank.
    commands.insert_resource(CamRig::new(initial_focus(&launch, sim), dy.atan2(dx) + launch.cam_yaw, launch.cam_pitch, launch.cam_dist));
    commands.spawn((
        Camera3d::default(),
        Projection::Perspective(PerspectiveProjection { fov: 0.62, near: 0.3, far: 60_000.0, ..default() }),
        Transform::from_xyz(0.0, 200.0, 200.0).looking_at(Vec3::ZERO, Vec3::Y),
        AtmosphereSettings::default(),
        AtmosphereEnvironmentMapLight::default(),
        Exposure { ev100: 13.0 },
        // The water reads how deep it is from the depth prepass.
        DepthPrepass,
        Tonemapping::AcesFitted,
        bevy::render::view::ColorGrading::default(),
        Bloom::NATURAL,
        DepthOfField { mode: DepthOfFieldMode::Bokeh, focal_distance: 260.0, aperture_f_stops: 0.006, ..default() },
    ));
}

/// Where a ray from the camera first meets the ground, in world metres.
pub fn ground_hit(world: &World, origin: &Origin, ray: Ray3d) -> Option<(f32, f32)> {
    let mut t = 0.0;
    while t < 30_000.0 {
        let p = ray.origin + *ray.direction * t;
        let (x, y) = from3(origin, p);
        if p.y <= world.height_f32(x, y).max(0.0) {
            return Some((x, y));
        }
        t += (t * 0.004).max(0.5);
    }
    None
}

/// The ground point under the mouse cursor, if any.
pub fn cursor_ground(
    windows: &Query<&Window>,
    cams: &Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    world: &World,
    origin: &Origin,
) -> Option<(f32, f32)> {
    let (Ok(win), Ok((cam, gt))) = (windows.single(), cams.single()) else { return None };
    let cursor = win.cursor_position()?;
    let ray = cam.viewport_to_world(gt, cursor).ok()?;
    ground_hit(world, origin, ray)
}

pub fn camera_control(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    time: Res<Time<Real>>,
    origin: Res<Origin>,
    s: Res<SimRes>,
    hud: Res<crate::hud::HudPointer>,
    windows: Query<&Window>,
    cams: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    mut rig: ResMut<CamRig>,
    mut cam: Query<(Entity, &mut Transform), With<Camera3d>>,
    mut commands: Commands,
) {
    // Real time, so the camera moves the same when the clock is paused or
    // running at x2048.
    let dt = time.delta_secs().min(0.1);
    let mut pan = Vec2::ZERO;
    for (k, v) in [
        (KeyCode::KeyW, Vec2::Y),
        (KeyCode::ArrowUp, Vec2::Y),
        (KeyCode::KeyS, -Vec2::Y),
        (KeyCode::ArrowDown, -Vec2::Y),
        (KeyCode::KeyD, Vec2::X),
        (KeyCode::ArrowRight, Vec2::X),
        (KeyCode::KeyA, -Vec2::X),
        (KeyCode::ArrowLeft, -Vec2::X),
    ] {
        if keys.pressed(k) {
            pan += v;
        }
    }
    // Pan in the camera's heading; speed scales with distance. The velocity
    // eases in and out (about a tenth of a second) so the view has weight
    // without lag.
    let fwd = Vec2::new(rig.yaw.cos(), rig.yaw.sin());
    let right = Vec2::new(fwd.y, -fwd.x);
    let want_vel = (fwd * pan.y + right * pan.x).normalize_or_zero() * rig.dist * 0.9;
    let k_pan = 1.0 - (-14.0 * dt).exp();
    rig.pan_vel = rig.pan_vel.lerp(want_vel, k_pan);
    let step = rig.pan_vel * dt;
    rig.focus += step;
    if keys.pressed(KeyCode::KeyQ) {
        rig.want_yaw += 1.4 * dt;
    }
    if keys.pressed(KeyCode::KeyE) {
        rig.want_yaw -= 1.4 * dt;
    }
    if keys.pressed(KeyCode::KeyR) {
        rig.want_pitch += 0.9 * dt;
    }
    if keys.pressed(KeyCode::KeyF) {
        rig.want_pitch -= 0.9 * dt;
    }
    // Middle-drag (or Alt + left-drag) orbits: across turns, up and down tilts.
    let orbit = mouse.pressed(MouseButton::Middle)
        || (mouse.pressed(MouseButton::Left) && (keys.pressed(KeyCode::AltLeft) || keys.pressed(KeyCode::AltRight)));
    if orbit && !hud.over_ui {
        rig.want_yaw -= motion.delta.x * 0.006;
        rig.want_pitch += motion.delta.y * 0.004;
    }
    rig.want_pitch = rig.want_pitch.clamp(0.12, 1.45);
    // The wheel over a panel is not for the camera. Each notch is a fixed
    // share of the distance, so the whole range (12 m to 30 km) is about
    // twenty-five notches; the view eases there and zooms toward the
    // ground under the cursor.
    if scroll.delta.y != 0.0 && !hud.over_ui {
        rig.want_dist = (rig.want_dist * 0.74f32.powf(scroll.delta.y.clamp(-5.0, 5.0))).clamp(12.0, 30_000.0);
        rig.zoom_anchor = cursor_ground(&windows, &cams, &s.sim.world, &origin).map(|(x, y)| Vec2::new(x, y));
    }
    let k = 1.0 - (-12.0 * dt).exp();
    let before = rig.dist;
    rig.dist = (rig.dist.ln() + (rig.want_dist.ln() - rig.dist.ln()) * k).exp();
    if (rig.dist - rig.want_dist).abs() < 0.01 * rig.want_dist {
        rig.dist = rig.want_dist;
    }
    if let Some(a) = rig.zoom_anchor {
        // Move the focus toward the anchor by the share the distance shrank
        // (away from it as it grows), which holds the anchor on screen.
        let share = 1.0 - rig.dist / before;
        let f = rig.focus;
        rig.focus = f + (a - f) * share;
        if rig.dist == rig.want_dist {
            rig.zoom_anchor = None;
        }
    }
    let (wy, wp) = (rig.want_yaw, rig.want_pitch);
    rig.yaw += (wy - rig.yaw) * k;
    rig.pitch += (wp - rig.pitch) * k;
    let world = &s.sim.world;
    let size = world.size_m() as f32;
    rig.focus = rig.focus.clamp(Vec2::ZERO, Vec2::splat(size));
    let ground = world.height_f32(rig.focus.x, rig.focus.y).max(0.0);
    let target = to3(&origin, rig.focus.x, rig.focus.y, ground);
    // Camera sits behind the focus, opposite the heading, never underground.
    let back = Vec3::new(-rig.yaw.cos(), 0.0, rig.yaw.sin());
    let offset = (back * rig.pitch.cos() + Vec3::Y * rig.pitch.sin()) * rig.dist;
    let mut eye = target + offset;
    let (ex, ey) = from3(&origin, eye);
    eye.y = eye.y.max(world.height_f32(ex, ey).max(0.0) + 3.0);
    for (e, mut tr) in &mut cam {
        *tr = Transform::from_translation(eye).looking_at(target, Vec3::Y);
        if rig.dof {
            commands.entity(e).insert(DepthOfField {
                mode: DepthOfFieldMode::Bokeh,
                focal_distance: rig.dist,
                // Gentle enough that a whole battalion stays sharp at mid zoom.
                aperture_f_stops: (2.8 / rig.dist).max(0.0008),
                ..default()
            });
        } else {
            commands.entity(e).remove::<DepthOfField>();
        }
    }
}
