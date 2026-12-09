//! The miniature camera: an orbit rig around a focus point on the ground,
//! with tilt-shift depth of field whose aperture scales with distance so the
//! model-table look holds at every zoom. Also owns ground picking.

use crate::{AppState, GameSet, Launch, Origin, from3, sim_bridge::SimRes, to3};
use bevy::{
    camera::Exposure,
    core_pipeline::{prepass::DepthPrepass, tonemapping::Tonemapping},
    input::mouse::AccumulatedMouseScroll,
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
            .add_systems(Update, camera_control.in_set(GameSet::Present));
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
    launch.look.unwrap_or(Vec2::new(bx, by))
}

fn setup(mut commands: Commands, launch: Res<Launch>, s: Res<SimRes>) {
    let sim = &s.sim;
    let (_, dir) = sim.world.battle_site();
    let (dx, dy) = dir.to_f32();
    // Frame the focus from its flank.
    commands.insert_resource(CamRig {
        focus: initial_focus(&launch, sim),
        yaw: dy.atan2(dx) + launch.cam_yaw,
        pitch: launch.cam_pitch,
        dist: launch.cam_dist,
        dof: true,
    });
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
    scroll: Res<AccumulatedMouseScroll>,
    time: Res<Time>,
    origin: Res<Origin>,
    s: Res<SimRes>,
    hud: Res<crate::hud::HudPointer>,
    mut rig: ResMut<CamRig>,
    mut cam: Query<(Entity, &mut Transform), With<Camera3d>>,
    mut commands: Commands,
) {
    let dt = time.delta_secs();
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
    // Pan in the camera's heading; speed scales with distance.
    let fwd = Vec2::new(rig.yaw.cos(), rig.yaw.sin());
    let right = Vec2::new(fwd.y, -fwd.x);
    let speed = rig.dist * 0.9 * dt;
    rig.focus += (fwd * pan.y + right * pan.x) * speed;
    if keys.pressed(KeyCode::KeyQ) {
        rig.yaw += 1.2 * dt;
    }
    if keys.pressed(KeyCode::KeyE) {
        rig.yaw -= 1.2 * dt;
    }
    if keys.pressed(KeyCode::KeyR) {
        rig.pitch = (rig.pitch + 0.8 * dt).min(1.45);
    }
    if keys.pressed(KeyCode::KeyF) {
        rig.pitch = (rig.pitch - 0.8 * dt).max(0.12);
    }
    // The wheel over a panel is not for the camera.
    if scroll.delta.y != 0.0 && !hud.over_ui {
        rig.dist = (rig.dist * 0.88f32.powf(scroll.delta.y.clamp(-5.0, 5.0))).clamp(12.0, 30_000.0);
    }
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
