//! Figures: infantry, cavalry, gun crews and their guns. The colours and the
//! rest of each regiment's command party are in `command.rs`.
//! Every figure of one type shares one mesh and one material, so Bevy draws
//! each type as a single instanced batch; the gait (leg swing and bob) runs in
//! the vertex shader (`figure.wesl`), driven by a per-figure `MeshTag`.
//! Positions blend between sim ticks. The fallen lie where they fell.

use crate::{AppState, GameSet, Origin, meshes, sim_bridge::SimRes, to3};
use bevy::{
    asset::embedded_asset,
    mesh::MeshTag,
    pbr::{ExtendedMaterial, MaterialExtension},
    prelude::*,
    render::render_resource::AsBindGroup,
    shader::ShaderRef,
};
use rl_sim::{Arm, SoldierState};

/// Figure material: the satin enamel plus the marching vertex stage.
pub type FigureMaterial = ExtendedMaterial<StandardMaterial, Gait>;

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
pub struct Gait {
    /// x: leg swing (radians), y: bob (m).
    #[uniform(100)]
    pub gait: Vec4,
    /// graphics: cloud shadows (see `clouds::SkyState::uniforms`).
    #[uniform(101)]
    pub sky: Vec4,
    #[uniform(102)]
    pub sun: Vec4,
}

impl MaterialExtension for Gait {
    fn vertex_shader() -> ShaderRef {
        "embedded://ridgeline_game/figure.wesl".into()
    }

    // The gait in the depth prepass and the shadow maps as well.
    fn prepass_vertex_shader() -> ShaderRef {
        "embedded://ridgeline_game/figure_prepass.wesl".into()
    }
}

pub const TAG_MOVING: u32 = 1 << 16;
pub const TAG_QUAD: u32 = 1 << 17;
/// graphics: out of the fight, so the men fidget (see `pose` in figure.wesl).
pub const TAG_EASE: u32 = 1 << 18;
/// graphics: a drummer beating.
pub const TAG_BEAT: u32 = 1 << 19;
/// graphics: a colour's cloth, rippling.
pub const TAG_FLAG: u32 = 1 << 20;
/// graphics: lies still (the fallen).
pub const TAG_STILL: u32 = 1 << 21;
/// The musket drill (see `drill_place` in figure.wesl): bits 22..23 the
/// state, bits 24..30 the progress through the reload cycle.
pub const TAG_DRILL_SHIFT: u32 = 22;
pub const TAG_PROGRESS_SHIFT: u32 = 24;
/// Folk, not soldiers: never drill. With it, bit 22 is a bivouac dance and
/// bit 23 a skirt (see `pose` in figure.wesl).
pub const TAG_FOLK: u32 = 1 << 31;

/// The drill bits of a figure's tag.
pub fn drill_bits(d: rl_sim::Drill) -> u32 {
    match d {
        rl_sim::Drill::Shoulder => 0,
        rl_sim::Drill::Cycle(f) => (1 << TAG_DRILL_SHIFT) | (((f.clamp(0.0, 1.0) * 127.0) as u32) << TAG_PROGRESS_SHIFT),
        rl_sim::Drill::Ready => 2 << TAG_DRILL_SHIFT,
        rl_sim::Drill::Present => 3 << TAG_DRILL_SHIFT,
    }
}

/// How long a man takes to fall, seconds.
const FALL_S: f32 = 0.7;

/// graphics: whether a battalion is out of the fight: no shot fired or taken
/// for a quarter of a minute, not charging. Its men stand easy and fidget.
pub fn at_ease(sim: &rl_sim::Sim, b: &rl_sim::Battalion) -> bool {
    let quiet = 60;
    // 0 and MAX both mean never.
    let since = |t: u64| t == u64::MAX || t == 0 || sim.tick.saturating_sub(t) > quiet;
    since(b.volley_tick) && since(b.last_fire_in) && b.charge.is_none() && b.morale != rl_sim::Morale::Routing
}

pub struct UnitsPlugin;

impl Plugin for UnitsPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "figure.wesl");
        embedded_asset!(app, "figure_prepass.wesl");
        app.add_plugins(MaterialPlugin::<FigureMaterial>::default());
        app.add_systems(OnEnter(AppState::Battle), setup)
            .add_systems(Update, (spawn_new, track_fallen, sync_figures).chain().in_set(GameSet::Sync));
    }
}

#[derive(Component)]
struct Figure(u32);

/// Drawn only in the figures zoom band.
#[derive(Component)]
pub struct Hidable;

/// A gun, drawn at its captain's position. (battalion, gun index)
#[derive(Component)]
struct Gun(u32, u32);

/// Meshes and materials for figures, kept so regiments raised during a
/// campaign get figures like those there from the start.
#[derive(Resource)]
struct FigureKit {
    enamel: Handle<StandardMaterial>,
    marching: Handle<FigureMaterial>,
    foot: [Handle<Mesh>; 2],
    horse: [Handle<Mesh>; 2],
    guns: [Handle<Mesh>; 2],
    /// M7: figures in each battalion's own uniform, one mesh per distinct
    /// uniform and arm, so men of one dress still draw as one batch.
    dressed: Vec<((rl_sim::custom::Uniform, bool), Handle<Mesh>)>,
}

impl FigureKit {
    fn dressed_mesh(&mut self, meshes: &mut Assets<Mesh>, u: rl_sim::custom::Uniform, horse: bool, side: usize) -> Handle<Mesh> {
        if let Some((_, h)) = self.dressed.iter().find(|(k, _)| *k == (u, horse)) {
            return h.clone();
        }
        let paint = meshes::Uniform::from_sim(&u);
        let mesh = if horse {
            meshes.add(meshes::horseman(&paint, [meshes::rgb(92, 62, 40), meshes::rgb(52, 36, 28)][side]))
        } else {
            meshes.add(meshes::soldier(&paint))
        };
        self.dressed.push(((u, horse), mesh.clone()));
        mesh
    }
}

/// When each man was first seen down, sim seconds (NaN: standing; -inf:
/// down before the battle was first drawn, so he lies still from the start).
#[derive(Resource, Default)]
struct Fallen {
    at: Vec<f32>,
    started: bool,
}

/// Note the moment each man goes down, so he can be drawn falling.
/// Runs in every zoom band, so men struck while the camera was far off lie
/// still when it comes back in.
fn track_fallen(s: Res<SimRes>, mut fallen: ResMut<Fallen>) {
    let sim = &s.sim;
    let now = sim.tick as f32 / rl_sim::TICKS_PER_SEC as f32 + s.sub_tick_s();
    let first = !fallen.started;
    fallen.started = true;
    let n = sim.soldiers.len();
    if fallen.at.len() < n {
        fallen.at.resize(n, f32::NAN);
    }
    for k in 0..n {
        let down = sim.soldiers.state[k] == SoldierState::Down;
        let at = &mut fallen.at[k];
        if down && at.is_nan() {
            *at = if first { f32::NEG_INFINITY } else { now };
        } else if !down && !at.is_nan() {
            // A replay scrubbed back: he stands again.
            *at = f32::NAN;
        }
    }
}

/// How many soldiers and battalions already have figures.
#[derive(Resource, Default)]
struct Spawned {
    soldiers: usize,
    bns: usize,
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut fig_materials: ResMut<Assets<FigureMaterial>>,
) {
    // Satin enamel: painted metal miniatures.
    let base = StandardMaterial {
        base_color: Color::WHITE,
        perceptual_roughness: 0.38,
        reflectance: 0.55,
        double_sided: true,
        cull_mode: None,
        ..default()
    };
    commands.insert_resource(FigureKit {
        enamel: materials.add(base.clone()),
        marching: fig_materials.add(FigureMaterial { base, extension: Gait { gait: Vec4::new(0.45, 0.05, 0.0, 0.0), ..default() } }),
        foot: [
            meshes.add(meshes::soldier(&meshes::Uniform::french_line())),
            meshes.add(meshes::soldier(&meshes::Uniform::british_line())),
        ],
        horse: [
            meshes.add(meshes::horseman(&meshes::french_hussar(), meshes::rgb(92, 62, 40))),
            meshes.add(meshes::horseman(&meshes::allied_dragoon(), meshes::rgb(52, 36, 28))),
        ],
        guns: [meshes.add(meshes::gun(true)), meshes.add(meshes::gun(false))],
        dressed: Vec::new(),
    });
    commands.insert_resource(Spawned::default());
    commands.insert_resource(Fallen::default());
}

/// Give figures to every soldier and battalion that has none yet: all of
/// them on the first frame, then any regiment raised since.
fn spawn_new(mut commands: Commands, mut kit: ResMut<FigureKit>, mut meshes: ResMut<Assets<Mesh>>, mut done: ResMut<Spawned>, sim: Res<SimRes>, band: Option<Res<crate::bands::ZoomBand>>) {
    let s = &sim.sim;
    if done.soldiers == s.soldiers.len() && done.bns == s.bns.len() {
        return;
    }
    // New figures start hidden unless the camera is in close.
    let vis = if band.is_some_and(|b| b.0.is_some_and(|b| b != crate::bands::Band::Figures)) { Visibility::Hidden } else { Visibility::Inherited };
    for k in done.soldiers..s.soldiers.len() {
        let b = &s.bns[s.soldiers.bn[k] as usize];
        let horse = b.kind == Arm::Cavalry;
        // M7: dressed sims paint each battalion in its own uniform.
        let mesh = match s.custom.dressed.then(|| s.custom.uniform(b.id)).flatten() {
            Some(u) => kit.dressed_mesh(&mut meshes, u, horse, b.side.idx()),
            None if horse => kit.horse[b.side.idx()].clone(),
            None => kit.foot[b.side.idx()].clone(),
        };
        commands.spawn((Figure(k as u32), Mesh3d(mesh), MeshMaterial3d(kit.marching.clone()), MeshTag::new(0), Transform::default(), Hidable, vis));
    }
    for b in &s.bns[done.bns..] {
        match b.kind {
            // graphics: the colours are carried by the command party (command.rs).
            Arm::Infantry => {}
            Arm::Artillery => {
                for g in 0..b.slots.companies {
                    commands.spawn((Hidable, Gun(b.id, g), Mesh3d(kit.guns[b.side.idx()].clone()), MeshMaterial3d(kit.enamel.clone()), Transform::default(), vis));
                }
            }
            Arm::Cavalry => {}
        }
    }
    done.soldiers = s.soldiers.len();
    done.bns = s.bns.len();
}

fn facing_rotation(fx: f32, fy: f32) -> Quat {
    let dir = Vec3::new(fx, 0.0, -fy).normalize_or(Vec3::NEG_Z);
    Transform::IDENTITY.looking_to(dir, Vec3::Y).rotation
}

fn sync_figures(
    s: Res<SimRes>,
    origin: Res<Origin>,
    mut figs: Query<(&Figure, &mut Transform, &mut MeshTag), Without<Gun>>,
    mut guns: Query<(&Gun, &mut Transform), Without<Figure>>,
    mut cost: ResMut<crate::capture::Costs>,
    band: Option<Res<crate::bands::ZoomBand>>,
    fallen: Res<Fallen>,
) {
    // Figures are hidden in the far bands; don't pay to place them.
    if band.is_some_and(|b| b.0.is_some_and(|b| b != crate::bands::Band::Figures)) {
        return;
    }
    let t0 = std::time::Instant::now();
    let alpha = s.alpha();
    let sim = &s.sim;
    let w = &sim.world;
    for (f, mut tr, mut tag) in &mut figs {
        let k = f.0 as usize;
        // Men of an aggregate are not on the ground: its block stands for
        // them. Stragglers are not on the field at all.
        // An enemy the player is not shown (see `crate::fog`) is not drawn.
        if sim.bns[sim.soldiers.bn[k] as usize].aggregated || sim.soldiers.state[k] == SoldierState::Gone || !s.shown(sim.soldiers.bn[k]) {
            tr.set_if_neq(Transform::from_scale(Vec3::ZERO));
            continue;
        }
        let (ax, ay) = s.prev.get(k).unwrap_or(&sim.soldiers.pos[k]).to_f32();
        let (bx, by) = sim.soldiers.pos[k].to_f32();
        let (x, y) = (ax + (bx - ax) * alpha, ay + (by - ay) * alpha);
        let (fx, fy) = sim.soldiers.facing[k].to_f32();
        if sim.soldiers.state[k] == SoldierState::Down {
            // Struck: he staggers back and falls, then lies on his back
            // across his last facing. Only write what changed, so still
            // figures cost no transform work.
            let now = sim.tick as f32 / rl_sim::TICKS_PER_SEC as f32 + s.sub_tick_s();
            let since = fallen.at.get(k).map_or(f32::INFINITY, |&a| if a.is_nan() { f32::INFINITY } else { now - a });
            let u = (since / FALL_S).clamp(0.0, 1.0);
            // Knees go first, then he topples, faster as he goes.
            let tip = u * u * (3.0 - 2.0 * u);
            let angle = std::f32::consts::FRAC_PI_2 * tip * tip.sqrt();
            let back = 0.35 * tip;
            tr.set_if_neq(Transform {
                translation: to3(&origin, x - fx * back, y - fy * back, w.height_f32(x, y) + 0.12 * tip - 0.25 * (u * (1.0 - u))),
                rotation: facing_rotation(fx, fy) * Quat::from_rotation_x(angle),
                scale: Vec3::ONE,
            });
            tag.set_if_neq(MeshTag::new((k as u32 & 0xffff) | if u >= 1.0 { TAG_STILL } else { 0 }));
            continue;
        }
        let moving = (bx - ax).abs() + (by - ay).abs() > 0.02 && !s.paused;
        let b = &sim.bns[sim.soldiers.bn[k] as usize];
        let quad = b.kind == Arm::Cavalry;
        let ease = !moving && at_ease(sim, b);
        // The musket drill: on the march muskets stay shouldered.
        let drill = if moving || quad { 0 } else { drill_bits(sim.drill(k, alpha)) };
        let bits = (k as u32 & 0xffff) | if moving { TAG_MOVING } else { 0 } | if quad { TAG_QUAD } else { 0 } | if ease { TAG_EASE } else { 0 } | drill;
        tag.set_if_neq(MeshTag::new(bits));
        tr.set_if_neq(Transform { translation: to3(&origin, x, y, w.height_f32(x, y)), rotation: facing_rotation(fx, fy), scale: Vec3::ONE });
    }
    for (g, mut tr) in &mut guns {
        let b = &sim.bns[g.0 as usize];
        if b.aggregated || !s.shown(g.0) {
            tr.scale = Vec3::ZERO;
            continue;
        }
        tr.scale = Vec3::ONE;
        let captain = (b.first + g.1 * b.slots.per_company) as usize;
        let (x, y) = sim.soldiers.pos[captain].to_f32();
        let (fx, fy) = b.facing.to_f32();
        // The gun stands two metres ahead of its captain.
        let (gx, gy) = (x + fx * 2.0, y + fy * 2.0);
        // Recoil: it jumps back for a moment after firing.
        let since = sim.tick.saturating_sub(sim.soldiers.fired[captain]) as f32 + alpha;
        let kick = if sim.soldiers.fired[captain] != u64::MAX && since < 4.0 { (1.0 - since / 4.0) * 0.8 } else { 0.0 };
        tr.translation = to3(&origin, gx - fx * kick, gy - fy * kick, w.height_f32(gx, gy));
        tr.rotation = facing_rotation(fx, fy);
    }
    cost.figures += t0.elapsed().as_secs_f64();
}
