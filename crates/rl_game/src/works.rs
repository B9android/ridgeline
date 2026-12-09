//! Field works: earthworks that grow as they are dug, and the blueprint ghost
//! that follows the cursor in build mode.
//!
//! Each work's mesh is rebuilt only when its progress has moved by a visible
//! amount. Meshes are draped on the same height function the sim uses, so a
//! trench on a slope sits on the slope.

use crate::{AppState, GameSet, Origin, meshes::{MeshBuilder, rgb}, sim_bridge::SimRes, to3};
use bevy::prelude::*;
use rl_rules::WorkKind;
use rl_sim::Side;
use rl_world::{Ground, World};

pub struct WorksPlugin;

impl Plugin for WorksPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Blueprint>()
            .add_systems(OnEnter(AppState::Battle), setup)
            .add_systems(Update, (sync_works, sync_ghost).in_set(GameSet::Sync));
    }
}

/// Build mode: which work is on the cursor, where, and whether it can go there.
#[derive(Resource, Default)]
pub struct Blueprint {
    pub kind: Option<WorkKind>,
    /// Cursor ground point and facing, world metres.
    pub at: Option<(Vec2, Vec2)>,
    pub valid: bool,
}

#[derive(Resource)]
struct WorkMaterials {
    earth: Handle<StandardMaterial>,
    ghost_ok: Handle<StandardMaterial>,
    ghost_bad: Handle<StandardMaterial>,
    staked: Handle<StandardMaterial>,
}

#[derive(Component)]
struct WorkVisual {
    id: u32,
    shown: f32,
}

#[derive(Component)]
struct Ghost;

fn setup(mut commands: Commands, mut materials: ResMut<Assets<StandardMaterial>>) {
    let earth = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        perceptual_roughness: 0.95,
        reflectance: 0.15,
        double_sided: true,
        cull_mode: None,
        ..default()
    });
    let ghost = |c: Color| StandardMaterial {
        base_color: c,
        unlit: true,
        alpha_mode: AlphaMode::Blend,
        double_sided: true,
        cull_mode: None,
        ..default()
    };
    commands.insert_resource(WorkMaterials {
        earth,
        ghost_ok: materials.add(ghost(Color::srgba(0.55, 0.78, 1.0, 0.45))),
        ghost_bad: materials.add(ghost(Color::srgba(1.0, 0.35, 0.3, 0.45))),
        // Placed works stay staked out in a fainter wash until complete.
        staked: materials.add(ghost(Color::srgba(0.85, 0.9, 1.0, 0.22))),
    });
}

/// Local frame of a work: centre, unit "along" (frontage) and "out" (toward
/// the enemy) vectors, in world metres.
struct Frame {
    c: Vec2,
    along: Vec2,
    out: Vec2,
}

impl Frame {
    fn new(c: Vec2, facing: Vec2) -> Frame {
        let out = facing.normalize_or(Vec2::Y);
        // Right-hand side of the facing, matching rl_core's V2::local_to_world.
        Frame { c, along: Vec2::new(out.y, -out.x), out }
    }
    fn at(&self, a: f32, d: f32) -> Vec2 {
        self.c + self.along * a + self.out * d
    }
}

fn drape(world: &World, o: &Origin, p: Vec2, h: f32) -> Vec3 {
    to3(o, p.x, p.y, world.height_f32(p.x, p.y).max(0.0) + h)
}

/// Sweep a cross-section `profile` of (distance out, height) along a straight
/// run from `a0` to `a1` (metres along the frame), in 2 m steps. `lift` scales
/// heights at a given position along the run (for embrasures).
fn sweep(
    mb: &mut MeshBuilder,
    world: &World,
    o: &Origin,
    f: &Frame,
    a0: f32,
    a1: f32,
    profile: &[(f32, f32)],
    lift: impl Fn(f32) -> f32,
    colors: &[[f32; 4]],
) {
    let steps = ((a1 - a0).abs() / 2.0).ceil().max(1.0) as usize;
    for i in 0..steps {
        let (s0, s1) = (a0 + (a1 - a0) * i as f32 / steps as f32, a0 + (a1 - a0) * (i + 1) as f32 / steps as f32);
        let (l0, l1) = (lift(s0), lift(s1));
        for j in 0..profile.len() - 1 {
            let (d0, h0) = profile[j];
            let (d1, h1) = profile[j + 1];
            let p = |s: f32, d: f32, h: f32| drape(world, o, f.at(s, d), h);
            mb.quad(p(s0, d0, h0 * l0), p(s1, d0, h0 * l1), p(s1, d1, h1 * l1), p(s0, d1, h1 * l0), colors[j % colors.len()]);
        }
    }
}

/// Mesh for a work at progress `p` (0..1). Earthworks grow in height and
/// depth as the labour goes in; an abatis grows tree by tree.
fn work_mesh(world: &World, o: &Origin, kind: WorkKind, c: Vec2, facing: Vec2, p: f32) -> Mesh {
    let mut mb = MeshBuilder::default();
    let f = Frame::new(c, facing);
    let (len, depth) = kind.footprint_m();
    let (len, depth) = (len as f32, depth as f32);
    let p = p.clamp(0.04, 1.0);
    let fresh = rgb(126, 96, 62);
    let dark = rgb(92, 70, 46);
    let turf = rgb(104, 112, 62);
    match kind {
        WorkKind::Trench => {
            // Ditch behind, parapet in front; earth thrown forward.
            let prof = [(-2.0, 0.0), (-1.4, -0.9 * p), (-0.3, -0.9 * p), (0.2, 0.9 * p), (1.0, 0.95 * p), (2.6, 0.0)];
            sweep(&mut mb, world, o, &f, -len / 2.0, len / 2.0, &prof, |_| 1.0, &[dark, dark, fresh, fresh, turf]);
        }
        WorkKind::Battery => {
            // Higher parapet with six embrasures cut for the guns.
            let prof = [(-3.0, 0.0), (-2.2, -0.4 * p), (-0.5, -0.3 * p), (0.0, 1.8 * p), (2.0, 1.9 * p), (depth - 2.0, 0.0)];
            let gun = len / 6.0;
            let lift = move |s: f32| {
                let k = ((s + len / 2.0) / gun).fract();
                if (0.4..0.6).contains(&k) { 0.45 } else { 1.0 }
            };
            sweep(&mut mb, world, o, &f, -len / 2.0, len / 2.0, &prof, lift, &[dark, dark, fresh, fresh, turf]);
        }
        WorkKind::Redoubt => {
            // Four faces, ditch outside. Each face is a sweep in its own frame.
            let half = len / 2.0;
            let prof = [(-1.5, 0.0), (0.0, 2.0 * p), (1.8, 2.1 * p), (2.6, 0.0), (3.0, -1.2 * p), (5.0, -1.2 * p), (5.6, 0.0)];
            for k in 0..4 {
                let a = k as f32 * std::f32::consts::FRAC_PI_2;
                let out = Vec2::from_angle(a).rotate(f.out);
                let face = Frame::new(c + out * (half - 3.0), out);
                sweep(&mut mb, world, o, &face, -half, half, &prof, |_| 1.0, &[fresh, fresh, turf, dark, dark, dark]);
            }
        }
        WorkKind::Abatis => {
            // Felled trees, crowns toward the enemy, laid in as they are cut.
            let trees = (len / 1.6) as usize;
            let laid = ((trees as f32) * p).ceil() as usize;
            for i in 0..laid {
                let s = -len / 2.0 + (i as f32 + 0.5) * len / trees as f32;
                let wob = ((i * 7919) % 13) as f32 / 13.0 - 0.5;
                let base = drape(world, o, f.at(s, -0.5), 0.2);
                let tip = drape(world, o, f.at(s + wob, depth * 0.6), 0.6);
                let t = Transform::from_translation((base + tip) / 2.0).looking_at(tip, Vec3::Y);
                mb.cuboid(&t, Vec3::ZERO, Vec3::new(0.12, 0.12, base.distance(tip) / 2.0), rgb(84, 62, 44));
                mb.blob(tip, Vec3::new(1.3, 0.8, 1.3), wob * 3.0, rgb(78, 86, 46));
            }
        }
    }
    mb.build()
}

/// Flat footprint of a work, draped 15 cm above the ground.
fn footprint_mesh(world: &World, o: &Origin, kind: WorkKind, c: Vec2, facing: Vec2) -> Mesh {
    let mut mb = MeshBuilder::default();
    let f = Frame::new(c, facing);
    let (len, depth) = kind.footprint_m();
    let (len, depth) = (len as f32, depth as f32);
    let (d0, d1) = if kind == WorkKind::Redoubt { (-depth / 2.0, depth / 2.0) } else { (-2.0, depth) };
    let white = [1.0, 1.0, 1.0, 1.0];
    let steps = (len / 2.0) as usize;
    for i in 0..steps {
        let s0 = -len / 2.0 + len * i as f32 / steps as f32;
        let s1 = -len / 2.0 + len * (i + 1) as f32 / steps as f32;
        let p = |s: f32, d: f32| drape(world, o, f.at(s, d), 0.15);
        mb.quad(p(s0, d0), p(s1, d0), p(s1, d1), p(s0, d1), white);
    }
    // An arrow toward the enemy.
    let tip = drape(world, o, f.at(0.0, d1 + 5.0), 0.15);
    mb.tri(drape(world, o, f.at(-2.0, d1 + 1.0), 0.15), drape(world, o, f.at(2.0, d1 + 1.0), 0.15), tip, white);
    mb.build()
}

/// Whether a work of this kind can go here, checked the way the sim checks it.
pub fn can_place(sim: &rl_sim::Sim, side: Side, kind: WorkKind, at: Vec2) -> bool {
    sim.rules(side).can_build(kind)
        && !matches!(sim.world.ground_at_m(at.x as i64, at.y as i64), Ground::Sea | Ground::River | Ground::Marsh)
}

fn sync_works(
    mut commands: Commands,
    s: Res<SimRes>,
    origin: Res<Origin>,
    mats: Res<WorkMaterials>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut shown: Query<(&mut WorkVisual, &Mesh3d)>,
) {
    let sim = &s.sim;
    let mut have = vec![false; sim.works.len()];
    for (mut v, mesh) in &mut shown {
        let w = &sim.works[v.id as usize];
        have[v.id as usize] = true;
        let p = w.progress().to_num::<f32>();
        if (p - v.shown).abs() >= 0.02 || (w.complete() && v.shown < 1.0) {
            let (c, f) = (Vec2::from(w.pos.to_f32()), Vec2::from(w.facing.to_f32()));
            if let Some(mut m) = meshes.get_mut(&mesh.0) {
                *m = work_mesh(&sim.world, &origin, w.kind, c, f, p);
            }
            v.shown = p;
        }
    }
    for w in sim.works.iter().filter(|w| !have[w.id as usize]) {
        let (c, f) = (Vec2::from(w.pos.to_f32()), Vec2::from(w.facing.to_f32()));
        let p = w.progress().to_num::<f32>();
        let mesh = meshes.add(work_mesh(&sim.world, &origin, w.kind, c, f, p));
        commands.spawn((WorkVisual { id: w.id, shown: p }, Mesh3d(mesh), MeshMaterial3d(mats.earth.clone()), Transform::default()));
        // Blueprint outline stays until the work is complete.
        let outline = meshes.add(footprint_mesh(&sim.world, &origin, w.kind, c, f));
        commands.spawn((BlueprintOutline(w.id), Mesh3d(outline), MeshMaterial3d(mats.staked.clone()), Transform::default()));
    }
}

#[derive(Component)]
pub struct BlueprintOutline(u32);

fn sync_ghost(
    mut commands: Commands,
    bp: Res<Blueprint>,
    s: Res<SimRes>,
    origin: Res<Origin>,
    mats: Res<WorkMaterials>,
    mut meshes: ResMut<Assets<Mesh>>,
    ghost: Query<Entity, With<Ghost>>,
    outlines: Query<(Entity, &BlueprintOutline)>,
) {
    for (e, o) in &outlines {
        if s.sim.works[o.0 as usize].complete() {
            commands.entity(e).despawn();
        }
    }
    for e in &ghost {
        commands.entity(e).despawn();
    }
    let (Some(kind), Some((at, facing))) = (bp.kind, bp.at) else { return };
    let mesh = meshes.add(footprint_mesh(&s.sim.world, &origin, kind, at, facing));
    let mat = if bp.valid { mats.ghost_ok.clone() } else { mats.ghost_bad.clone() };
    commands.spawn((Ghost, Mesh3d(mesh), MeshMaterial3d(mat), Transform::default()));
}
