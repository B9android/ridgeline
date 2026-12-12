//! Water as poured resin: the sea, lakes and rivers share one shader
//! (`water.wesl`) that colours the water by how deep it is, read from the
//! depth prepass, draws a wet line at the shore, and ripples the reflection.
//! It washes to flat map blue in the survey band and ices over in a frost.
//! Render only: nothing here reads back into the sim.

use crate::{AppState, GameSet, camera::CamRig, sim_bridge::SimRes};
use bevy::{
    asset::embedded_asset,
    pbr::{ExtendedMaterial, MaterialExtension},
    prelude::*,
    render::render_resource::AsBindGroup,
    shader::ShaderRef,
};
use rl_sim::weather::Sky;

pub struct WaterPlugin;

impl Plugin for WaterPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "water.wesl");
        app.add_plugins(MaterialPlugin::<WaterMaterial>::default())
            .add_systems(Update, update_water.in_set(GameSet::Present).run_if(in_state(AppState::Battle)));
    }
}

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
pub struct Resin {
    /// x: map blend 0..1, y: flow (m/s), z: rain 0..1, w: frozen 0..1.
    #[uniform(100)]
    pub look: Vec4,
    /// rgb: shallow tint (linear), a: metres of water before the bed is hidden.
    #[uniform(100)]
    pub shallow: Vec4,
    /// rgb: deep colour (linear), a: swell (1 open sea, 0 still water).
    #[uniform(100)]
    pub deep: Vec4,
}

impl MaterialExtension for Resin {
    fn fragment_shader() -> ShaderRef {
        "embedded://ridgeline_game/water.wesl".into()
    }
}

pub type WaterMaterial = ExtendedMaterial<StandardMaterial, Resin>;

/// Every water material, so the band and the weather can reach them.
#[derive(Component)]
pub struct Water;

#[derive(Clone, Copy)]
pub enum Body {
    Sea,
    Lake,
    River,
    Rapids,
}

fn lin(r: f32, g: f32, b: f32) -> Vec3 {
    let c = Color::srgb(r, g, b).to_linear();
    Vec3::new(c.red, c.green, c.blue)
}

pub fn material(mats: &mut Assets<WaterMaterial>, body: Body) -> Handle<WaterMaterial> {
    // history: the sea runs a swell in from the prevailing wind and breaks
    // in surf on the beaches; lakes only chop a little.
    let swell = match body {
        Body::Sea => 1.0,
        Body::Lake => 0.25,
        Body::River | Body::Rapids => 0.0,
    };
    let (shallow, clarity, deep, rough, flow) = match body {
        // Sea: sandy green over the shelf, deep blue-green beyond.
        Body::Sea => (lin(0.38, 0.62, 0.58), 3.5, lin(0.05, 0.18, 0.26), 0.07, 0.0),
        // Lakes: peaty, darker and stiller.
        Body::Lake => (lin(0.32, 0.46, 0.40), 2.0, lin(0.06, 0.16, 0.20), 0.05, 0.0),
        Body::River => (lin(0.36, 0.48, 0.42), 1.2, lin(0.09, 0.20, 0.22), 0.08, 0.6),
        Body::Rapids => (lin(0.62, 0.70, 0.70), 0.6, lin(0.38, 0.48, 0.50), 0.35, 1.8),
    };
    mats.add(WaterMaterial {
        base: StandardMaterial {
            base_color: Color::WHITE,
            perceptual_roughness: rough,
            reflectance: 0.5,
            alpha_mode: AlphaMode::Blend,
            double_sided: true,
            cull_mode: None,
            ..default()
        },
        extension: Resin {
            look: Vec4::new(0.0, flow, 0.0, 0.0),
            shallow: shallow.extend(clarity),
            deep: deep.extend(swell),
        },
    })
}

/// Map blend, rain and ice from the camera and the sim's weather.
fn update_water(
    rig: Res<CamRig>,
    s: Res<SimRes>,
    bodies: Query<&MeshMaterial3d<WaterMaterial>, With<Water>>,
    mut mats: ResMut<Assets<WaterMaterial>>,
    mut last: Local<Option<(i32, i32, i32)>>,
) {
    let map = crate::bands::map_blend(&rig);
    let w = &s.sim.weather;
    let rain = match w.sky {
        Sky::Rain => 0.6,
        Sky::Storm => 1.0,
        _ => 0.0,
    };
    let temp: f32 = w.temp_c.to_num();
    // Still water skins over after a hard frost; this is only the look.
    let ice = ((-temp - 2.0) / 6.0).clamp(0.0, 1.0);
    let key = ((map * 100.0) as i32, (rain * 10.0) as i32, (ice * 20.0) as i32);
    if *last == Some(key) {
        return;
    }
    *last = Some(key);
    let mut seen = Vec::new();
    for m in &bodies {
        if seen.contains(&m.0.id()) {
            continue;
        }
        seen.push(m.0.id());
        if let Some(mut mat) = mats.get_mut(&m.0) {
            mat.extension.look.x = map;
            mat.extension.look.z = rain;
            // Running water does not freeze in an ordinary winter.
            mat.extension.look.w = if mat.extension.look.y > 0.0 { 0.0 } else { ice };
        }
    }
}
