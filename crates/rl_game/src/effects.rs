//! Powder smoke and couriers: the things that make a battle read at a glance.
//!
//! The lingering bank of smoke is drawn straight from the sim's smoke field,
//! the same field that spoils aim and hides units, so what you see is what
//! blinds them; it drifts with the sim's wind. The flash and jet of each shot
//! are `fire.rs`'s. Couriers are drawn as single riders galloping between
//! officers and battalions.

use crate::{AppState, GameSet, Origin, meshes, sim_bridge::SimRes, to3};
use bevy::{light::NotShadowCaster, prelude::*};
use rl_sim::smoke::{CELL_M, OPAQUE};

pub struct EffectsPlugin;

impl Plugin for EffectsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(AppState::Battle), setup)
            .add_systems(Update, (draw_smoke_field, sync_couriers).chain().in_set(GameSet::Sync));
    }
}

const SMOKE_LEVELS: usize = 8;
/// Cloud banks drawn from the smoke field, densest cells first.
const HAZE_POOL: usize = 1200;
/// Cells thinner than this are not drawn.
const HAZE_MIN: u16 = 25;

/// The sim's wind, metres per second east and north.
fn wind(s: &SimRes) -> Vec2 {
    let (x, y) = s.sim.smoke.wind.to_f32();
    Vec2::new(x, y)
}

#[derive(Resource)]
struct EffectAssets {
    haze: Vec<Handle<StandardMaterial>>,
    riders: [Handle<Mesh>; 2],
    enamel: Handle<StandardMaterial>,
}

#[derive(Component)]
struct Rider(usize);

/// One cloud bank from the pool that draws the smoke field.
#[derive(Component)]
struct Haze(usize);

fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    let haze: Vec<Handle<StandardMaterial>> = (0..SMOKE_LEVELS)
        .map(|i| {
            let a = 0.06 + 0.4 * (i as f32 / (SMOKE_LEVELS - 1) as f32);
            materials.add(StandardMaterial {
                base_color: Color::srgba(0.9, 0.89, 0.86, a),
                alpha_mode: AlphaMode::Blend,
                perceptual_roughness: 1.0,
                reflectance: 0.0,
                ..default()
            })
        })
        .collect();
    let enamel = materials.add(StandardMaterial { base_color: Color::WHITE, perceptual_roughness: 0.4, ..default() });
    let puff = meshes.add(meshes::smoke_puff());
    for i in 0..HAZE_POOL {
        commands.spawn((
            Haze(i),
            Mesh3d(puff.clone()),
            MeshMaterial3d(haze[0].clone()),
            NotShadowCaster,
            Transform::default(),
            Visibility::Hidden,
        ));
    }
    commands.insert_resource(EffectAssets {
        haze,
        riders: [
            meshes.add(meshes::horseman(&meshes::Uniform::french_line(), meshes::rgb(70, 50, 36))),
            meshes.add(meshes::horseman(&meshes::Uniform::british_line(), meshes::rgb(70, 50, 36))),
        ],
        enamel,
    });
}

/// Lay a cloud bank over each of the densest smoke cells.
fn draw_smoke_field(
    s: Res<SimRes>,
    origin: Res<Origin>,
    fx: Res<EffectAssets>,
    mut banks: Query<(&Haze, &mut Transform, &mut Visibility, &mut MeshMaterial3d<StandardMaterial>)>,
) {
    let field = &s.sim.smoke;
    let cells = field.densest(HAZE_POOL, HAZE_MIN);
    let w = &s.sim.world;
    // Ease the bank along with the wind between whole-cell shifts.
    let drift = wind(&s) * s.sub_tick_s();
    let cell = CELL_M as f32;
    for (h, mut tr, mut vis, mut mat) in &mut banks {
        let Some(&(cx, cy, d)) = cells.get(h.0) else {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        };
        let (mut x, mut y) = field.cell_centre(cx, cy);
        // A fixed jitter per cell breaks up the grid.
        let j = ((cx * 7919 + cy * 104_729) % 1000) as f32 / 1000.0;
        x += (j - 0.5) * cell * 0.6 + drift.x;
        y += ((j * 7.0).fract() - 0.5) * cell * 0.6 + drift.y;
        let k = (d as f32 / OPAQUE as f32).min(1.6);
        let size = cell * (0.55 + 0.25 * k);
        tr.translation = to3(&origin, x, y, w.height_f32(x, y).max(0.0) + 0.5);
        tr.scale = Vec3::new(size, size * (0.35 + 0.25 * k), size);
        tr.rotation = Quat::from_rotation_y(j * std::f32::consts::TAU);
        let level = ((k.min(1.0) * (SMOKE_LEVELS - 1) as f32).round() as usize).min(SMOKE_LEVELS - 1);
        if mat.0 != fx.haze[level] {
            mat.0 = fx.haze[level].clone();
        }
        vis.set_if_neq(Visibility::Inherited);
    }
}

fn sync_couriers(
    mut commands: Commands,
    s: Res<SimRes>,
    origin: Res<Origin>,
    fx: Res<EffectAssets>,
    mut riders: Query<(Entity, &Rider, &mut Transform)>,
) {
    let couriers = &s.sim.couriers;
    let w = &s.sim.world;
    let mut have = vec![false; couriers.len()];
    for (e, r, mut tr) in &mut riders {
        let Some(c) = couriers.get(r.0) else {
            commands.entity(e).despawn();
            continue;
        };
        have[r.0] = true;
        let (x, y) = c.pos.to_f32();
        let (tx, ty) = s.sim.bns[c.to as usize].pos.to_f32();
        let dir = Vec3::new(tx - x, 0.0, -(ty - y)).normalize_or(Vec3::NEG_Z);
        tr.translation = to3(&origin, x, y, w.height_f32(x, y));
        tr.rotation = Transform::IDENTITY.looking_to(dir, Vec3::Y).rotation;
    }
    // The enemy's riders are seen only when the whole field is.
    for (i, c) in couriers.iter().enumerate().filter(|(i, c)| !have[*i] && (c.side == crate::input::PLAYER || s.fog.is_empty())) {
        let (x, y) = c.pos.to_f32();
        commands.spawn((
            Rider(i),
            Mesh3d(fx.riders[c.side.idx()].clone()),
            MeshMaterial3d(fx.enamel.clone()),
            Transform::from_translation(to3(&origin, x, y, w.height_f32(x, y))),
        ));
    }
}
