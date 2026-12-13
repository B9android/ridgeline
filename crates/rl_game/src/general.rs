//! Slice 1: the general on the field. Each side's generals ride with a
//! small staff (two aides); the player's general also has his presence
//! drawn as a gilt ring on the ground (men inside it take heart, see
//! `rl_sim::command::PRESENCE_M`) and a line to the post he was sent to.
//! A fallen general is no longer drawn; a wounded one rides on, his ring
//! gone. Enemy generals are drawn only when the player sees the whole field.

use crate::{AppState, GameSet, Origin, input::PLAYER, meshes, sim_bridge::SimRes, to3};
use bevy::prelude::*;
use rl_sim::Hurt;

pub struct GeneralPlugin;

impl Plugin for GeneralPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(AppState::Battle), setup)
            .add_systems(Update, place.in_set(GameSet::Sync))
            .add_systems(Update, presence.in_set(GameSet::Present));
    }
}

/// (officer, 0 = the general, 1 and 2 = his aides)
#[derive(Component)]
struct Rider(u32, u8);

#[derive(Resource)]
struct Kit {
    general: [Handle<Mesh>; 2],
    aide: [Handle<Mesh>; 2],
    enamel: Handle<StandardMaterial>,
}

fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    let horse = meshes::rgb(40, 30, 24);
    let grey = meshes::rgb(150, 146, 140);
    let (fr, gb) = (meshes::Uniform::french_line(), meshes::Uniform::british_line());
    commands.insert_resource(Kit {
        general: [meshes.add(meshes::mounted_officer(&fr, grey)), meshes.add(meshes::mounted_officer(&gb, grey))],
        aide: [meshes.add(meshes::mounted_officer(&fr, horse)), meshes.add(meshes::mounted_officer(&gb, horse))],
        enamel: materials.add(StandardMaterial { base_color: Color::WHITE, perceptual_roughness: 0.4, ..default() }),
    });
}

fn place(mut commands: Commands, s: Res<SimRes>, origin: Res<Origin>, kit: Option<Res<Kit>>, mut riders: Query<(&Rider, &mut Transform)>, mut spawned: Local<usize>) {
    let Some(kit) = kit else { return };
    let sim = &s.sim;
    let w = &sim.world;
    for o in &sim.officers[*spawned..] {
        for k in 0..3u8 {
            let mesh = if k == 0 { kit.general[o.side.idx()].clone() } else { kit.aide[o.side.idx()].clone() };
            commands.spawn((Rider(o.id, k), Mesh3d(mesh), MeshMaterial3d(kit.enamel.clone()), Transform::from_scale(Vec3::ZERO), DespawnOnExit(AppState::Battle)));
        }
    }
    *spawned = sim.officers.len();
    for (r, mut tr) in &mut riders {
        let Some(o) = sim.officers.get(r.0 as usize) else { continue };
        let shown = o.hurt != Hurt::Fallen && (o.side == PLAYER || s.fog.is_empty());
        if !shown {
            tr.set_if_neq(Transform::from_scale(Vec3::ZERO));
            continue;
        }
        // He faces the nearest of his men; the aides ride a few metres behind.
        let (x, y) = o.pos.to_f32();
        let face = o
            .units
            .iter()
            .filter_map(|&u| sim.bns.get(u as usize))
            .filter(|b| b.alive > 0)
            .map(|b| Vec2::from(b.pos.to_f32()) - Vec2::new(x, y))
            .min_by(|a, b| a.length_squared().total_cmp(&b.length_squared()))
            .map(|d| d.normalize_or(Vec2::Y))
            .unwrap_or(Vec2::Y);
        let side = Vec2::new(face.y, -face.x);
        let at = match r.1 {
            0 => Vec2::new(x, y),
            1 => Vec2::new(x, y) - face * 4.0 + side * 3.0,
            _ => Vec2::new(x, y) - face * 4.0 - side * 3.0,
        };
        let rotation = Transform::IDENTITY.looking_to(Vec3::new(face.x, 0.0, -face.y), Vec3::Y).rotation;
        tr.set_if_neq(Transform { translation: to3(&origin, at.x, at.y, w.height_f32(at.x, at.y)), rotation, scale: Vec3::splat(if r.1 == 0 { 1.15 } else { 1.0 }) });
    }
}

/// The player's general: his presence on the ground, and a line to his post.
fn presence(s: Res<SimRes>, origin: Res<Origin>, mut gizmos: Gizmos) {
    let sim = &s.sim;
    let gilt = Color::srgba(0.95, 0.78, 0.3, 0.7);
    for o in sim.officers.iter().filter(|o| o.side == PLAYER && o.hurt == Hurt::Fit) {
        let (x, y) = o.pos.to_f32();
        crate::overlay::ground_arc(&mut gizmos, &sim.world, &origin, Vec2::new(x, y), rl_sim::command::PRESENCE_M as f32, None, gilt);
        if let Some(p) = o.post {
            let (px, py) = p.to_f32();
            if (px - x).abs() + (py - y).abs() > 5.0 {
                let a = to3(&origin, x, y, sim.world.height_f32(x, y) + 2.0);
                let b = to3(&origin, px, py, sim.world.height_f32(px, py) + 2.0);
                gizmos.line(a, b, gilt.with_alpha(0.5));
            }
        }
    }
}
