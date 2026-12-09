//! Sky, sun and exposure. The sun is placed from the sim clock, date and
//! latitude with simple solar geometry, so time of day is part of the sim.

use crate::{AppState, GameSet, sim_bridge::SimRes};
use bevy::{
    camera::Exposure,
    render::view::ColorGrading,
    pbr::AtmosphereSettings,
    light::{Atmosphere, CascadeShadowConfigBuilder, SunDisk, atmosphere::ScatteringMedium, light_consts::lux},
    prelude::*,
};

pub struct SkyPlugin;

impl Plugin for SkyPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Daylight>()
            .add_systems(OnEnter(AppState::Battle), setup).add_systems(Update, (update_sun, map_haze).in_set(GameSet::Present));
    }
}

#[derive(Component)]
pub struct Sun;

/// How dark it is, for things that light up: 0 by day, 1 from a little after
/// sunset to a little before sunrise.
#[derive(Resource, Default)]
pub struct Daylight {
    pub dusk: f32,
}

fn setup(mut commands: Commands, mut media: ResMut<Assets<ScatteringMedium>>) {
    let medium = media.add(ScatteringMedium::earth(256, 256));
    commands.spawn(Atmosphere::earth(medium));
    commands.spawn((
        Sun,
        DirectionalLight { shadow_maps_enabled: true, illuminance: lux::RAW_SUNLIGHT, ..default() },
        SunDisk::EARTH,
        CascadeShadowConfigBuilder {
            num_cascades: 4,
            minimum_distance: 0.5,
            first_cascade_far_bound: 80.0,
            maximum_distance: 5_000.0,
            ..default()
        }
        .build(),
        Transform::from_xyz(1.0, 1.0, 0.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
}

/// The light's mood, graded like a photograph of the model: warm and a
/// touch richer in the low sun, cool and drained of colour by moonlight,
/// flatter and greyer under cloud. The paper map stays true.
fn grading(up: f32, night: f32, share: f32, map: f32) -> ColorGrading {
    let low_sun = smooth(0.4, 0.03, up) * (1.0 - night);
    let grey = 1.0 - share;
    let k = 1.0 - map;
    let mut g = ColorGrading::default();
    g.global.temperature = k * (0.10 * low_sun - 0.12 * night - 0.03 * grey);
    g.global.tint = k * (0.02 * low_sun);
    g.global.post_saturation = 1.0 + k * (0.08 + 0.10 * low_sun - 0.45 * night - 0.22 * grey);
    g.midtones.contrast = 1.0 + k * (0.06 - 0.08 * grey);
    g.shadows.lift = k * (0.01 * night);
    g
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The survey map is paper on a desk, not land seen through miles of air:
/// the aerial haze thins away as the map comes in.
fn map_haze(rig: Option<Res<crate::camera::CamRig>>, mut cams: Query<&mut AtmosphereSettings>) {
    let Some(rig) = rig else { return };
    let t = crate::bands::map_blend(&rig);
    let want = 32_000.0 + (300.0 - 32_000.0) * t;
    for mut a in &mut cams {
        if (a.aerial_view_lut_max_distance - want).abs() > 1.0 {
            a.aerial_view_lut_max_distance = want;
        }
    }
}

pub fn update_sun(
    s: Res<SimRes>,
    mut daylight: ResMut<Daylight>,
    rig: Option<Res<crate::camera::CamRig>>,
    mut sun: Query<(&mut Transform, &mut DirectionalLight), With<Sun>>,
    mut cam: Query<(&mut Exposure, Option<&mut ColorGrading>), With<Camera3d>>,
) {
    let sim = &s.sim;
    let secs = sim.time_of_day_s() as f32 + s.sub_tick_s();
    let hour = secs / 3600.0;
    let lat = (sim.clock.latitude_e2 as f32 / 100.0).to_radians();
    let decl = (-23.44f32).to_radians() * ((std::f32::consts::TAU / 365.0) * (sim.clock.day_of_year as f32 + 10.0)).cos();
    let h = ((hour - 12.0) * 15.0).to_radians();
    let east = -decl.cos() * h.sin();
    let north = decl.sin() * lat.cos() - decl.cos() * h.cos() * lat.sin();
    let up = decl.sin() * lat.sin() + decl.cos() * h.cos() * lat.cos();
    let dir = Vec3::new(east, up, -north).normalize();
    let night = (-up * 6.0).clamp(0.0, 1.0);
    let day = up > -0.05;
    for (mut tr, mut light) in &mut sun {
        // At night a stylised moon takes over from the opposite side.
        let d = if day { dir } else { Vec3::new(-dir.x, 0.6, -dir.z).normalize() };
        *tr = Transform::from_translation(d).looking_at(Vec3::ZERO, Vec3::Y);
        // terrain: cloud takes its share of the sun.
        let share = crate::weather::sun_share(sim.weather.sky);
        light.illuminance = if day { lux::RAW_SUNLIGHT * share } else { 2_000.0 * share.sqrt() };
        light.color = if day { Color::WHITE } else { Color::srgb(0.55, 0.66, 1.0) };
    }
    let share = crate::weather::sun_share(sim.weather.sky);
    daylight.dusk = smooth(0.10, -0.04, up).max(smooth(0.3, 0.0, share) * smooth(0.25, 0.05, up));
    let map = rig.as_deref().map_or(0.0, crate::bands::map_blend);
    let grade = grading(up, night, share, map);
    for (mut e, g) in &mut cam {
        // terrain: the eye opens up a little under a grey sky. At night it
        // opens less than it would, so the night reads as night.
        e.ev100 = 13.6 - 6.0 * smooth(0.22, -0.12, up) + 1.7 * night + 0.35 * share.log2();
        if let Some(mut g) = g
            && (g.global.temperature != grade.global.temperature
                || g.global.post_saturation != grade.global.post_saturation
                || g.midtones.contrast != grade.midtones.contrast)
        {
            *g = grade.clone();
        }
    }
}
