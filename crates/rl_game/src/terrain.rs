//! Terrain, water (sea, lakes, rivers), roads, tracks, streets and trees, all
//! built from the same world height function the sim uses. Buildings,
//! bridges, forts and herds are in `landmarks.rs`.
//!
//! The ground is cut into 512 m chunks whose level of detail follows the
//! camera (4, 8 or 16 m between vertices, with skirts to hide the cracks).
//! Chunks and their trees are rebuilt on the async compute pool as the
//! camera moves, nearest first, and swapped in when ready, so nothing
//! stalls a frame. The ground uses `bands::GroundMaterial`, which blends to
//! the survey-map look as the camera climbs (see `bands.rs`).

use crate::meshes::{MeshBuilder, rgb};
use crate::water::{Body, Water, WaterMaterial};
use crate::{GameSet, Origin, camera::CamRig, to3};
use bevy::{
    asset::RenderAssetUsages,
    mesh::Indices,
    prelude::*,
    render::render_resource::PrimitiveTopology,
    tasks::{AsyncComputeTaskPool, Task, futures::check_ready},
};
use rl_core::{lattice, mix64};
use rl_world::{Ground, World};
use std::sync::Arc;

const CHUNK_M: f32 = 512.0;
/// Trees stand on chunks this close to the camera's focus...
const TREES_IN_M: f32 = 2_600.0;
/// ...and are cleared from chunks this far away.
const TREES_OUT_M: f32 = 3_400.0;
/// Chunk rebuilds in flight at once.
const MAX_TASKS: usize = 6;

/// Builds the static landscape once, on entering a battle, then keeps the
/// ground's detail and the trees around the camera.
pub struct TerrainPlugin;

impl Plugin for TerrainPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(crate::AppState::Battle), setup)
            .add_systems(Update, (stream, trees_on_map).in_set(GameSet::Present).after(crate::camera::camera_control))
            .add_systems(Update, crate::landmarks::light_windows.in_set(GameSet::Present).after(crate::sky::update_sun));
    }
}

/// One 512 m square of ground and its trees.
struct Chunk {
    x0: f32,
    y0: f32,
    ground: Entity,
    /// Vertex spacing of the mesh shown now.
    spacing: f32,
    ground_task: Option<Task<(f32, Mesh)>>,
    trees: Option<Entity>,
    tree_task: Option<Task<Option<Mesh>>>,
}

#[derive(Resource)]
struct Streamer {
    world: Arc<World>,
    origin: Origin,
    chunks: Vec<Chunk>,
    flat: Handle<StandardMaterial>,
    /// graphics: the trees' material, which bends them in the wind.
    leaves: Handle<crate::clouds::FoliageMaterial>,
}

/// Distance from a point to the nearest point of a chunk, metres.
fn chunk_dist(x0: f32, y0: f32, p: Vec2) -> f32 {
    let dx = (x0 - p.x).max(p.x - (x0 + CHUNK_M)).max(0.0);
    let dy = (y0 - p.y).max(p.y - (y0 + CHUNK_M)).max(0.0);
    (dx * dx + dy * dy).sqrt()
}

/// The vertex spacing a chunk wants: fine near the focus, coarse far off and
/// when the camera is high enough that fine detail would be sub-pixel.
fn want_spacing(d: f32, cam_dist: f32) -> f32 {
    let by_range = if d < 1_200.0 {
        4.0
    } else if d < 3_000.0 {
        8.0
    } else {
        16.0
    };
    let floor = if cam_dist > 9_000.0 {
        16.0
    } else if cam_dist > 3_500.0 {
        8.0
    } else {
        4.0
    };
    f32::max(by_range, floor)
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut waters: ResMut<Assets<WaterMaterial>>,
    mut grounds: ResMut<Assets<crate::bands::GroundMaterial>>,
    mut foliage: ResMut<Assets<crate::clouds::FoliageMaterial>>,
    sim: Res<crate::sim_bridge::SimRes>,
    launch: Res<crate::Launch>,
    origin: Res<Origin>,
) {
    let ground = crate::bands::ground_material(&mut grounds);
    if let Some(mut g) = grounds.get_mut(&ground) {
        g.extension.origin = Vec4::new(origin.x, origin.y, 0.0, 0.0);
    }
    commands.insert_resource(crate::bands::Ground(ground.clone()));
    let world = sim.sim.world.clone();
    let focus = crate::camera::initial_focus(&launch, &sim.sim);
    let flat = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        perceptual_roughness: 0.85,
        double_sided: true,
        cull_mode: None,
        ..default()
    });

    let leaves = crate::clouds::foliage_material(&mut foliage);
    commands.insert_resource(crate::clouds::Foliage(leaves.clone()));

    // The first view is built here, in full, so the first frame is complete.
    let size = world.size_m() as f32;
    let n = (size / CHUNK_M).ceil() as i32;
    let mut chunks = Vec::new();
    for cj in 0..n {
        for ci in 0..n {
            let (x0, y0) = (ci as f32 * CHUNK_M, cj as f32 * CHUNK_M);
            // Skip chunks that are entirely deep sea.
            if chunk_all_sea(&world, x0, y0) {
                continue;
            }
            let d = chunk_dist(x0, y0, focus);
            let spacing = want_spacing(d, launch.cam_dist);
            let mesh = chunk_mesh(&world, &origin, x0, y0, spacing);
            let ground = commands.spawn((Mesh3d(meshes.add(mesh)), MeshMaterial3d(ground.clone()))).id();
            let trees = if d < TREES_IN_M {
                tree_mesh(&world, &origin, x0, y0).map(|m| commands.spawn((Mesh3d(meshes.add(m)), MeshMaterial3d(leaves.clone()), TreeChunk)).id())
            } else {
                None
            };
            chunks.push(Chunk { x0, y0, ground, spacing, ground_task: None, trees, tree_task: None });
        }
    }

    // The sea: a sheet of resin slightly below zero so the beaches read.
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(size * 3.0, size * 3.0))),
        MeshMaterial3d(crate::water::material(&mut waters, Body::Sea)),
        Water,
        Transform::from_translation(to3(&origin, size / 2.0, size / 2.0, -0.25)),
    ));
    spawn_water(&mut commands, &mut meshes, &mut waters, &world, &origin);
    spawn_roads(&mut commands, &mut meshes, &flat, &world, &origin);
    crate::landmarks::spawn_landmarks(&mut commands, &mut meshes, &mut materials, &flat, &world, &origin);
    commands.insert_resource(Streamer { world, origin: *origin, chunks, flat, leaves });
}

/// Trees, so the zoom bands can hide them on the map.
#[derive(Component)]
pub struct TreeChunk;

/// The survey map has no model trees: its woods are drawn in ink.
fn trees_on_map(rig: Option<Res<CamRig>>, mut trees: Query<&mut Visibility, With<TreeChunk>>) {
    let Some(rig) = rig else { return };
    let show = crate::bands::map_blend(&rig) < 0.5;
    let v = if show { Visibility::Inherited } else { Visibility::Hidden };
    for mut vis in &mut trees {
        vis.set_if_neq(v);
    }
}

/// Keep the ground's detail and the trees following the camera. Finished
/// rebuilds are swapped in; new ones start nearest the focus first.
fn stream(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    rig: Option<Res<CamRig>>,
    st: Option<ResMut<Streamer>>,
    mut ground_q: Query<&mut Mesh3d>,
) {
    let (Some(rig), Some(mut st)) = (rig, st) else { return };
    let st = &mut *st;
    // Collect what has finished.
    let mut busy = 0;
    for c in &mut st.chunks {
        if let Some(task) = c.ground_task.as_mut() {
            if let Some((spacing, mesh)) = check_ready(task) {
                if let Ok(mut m) = ground_q.get_mut(c.ground) {
                    m.0 = meshes.add(mesh);
                }
                c.spacing = spacing;
                c.ground_task = None;
            } else {
                busy += 1;
            }
        }
        if let Some(task) = c.tree_task.as_mut() {
            if let Some(mesh) = check_ready(task) {
                c.tree_task = None;
                if let Some(mesh) = mesh {
                    let e = commands.spawn((Mesh3d(meshes.add(mesh)), MeshMaterial3d(st.leaves.clone()), TreeChunk)).id();
                    c.trees = Some(e);
                }
            } else {
                busy += 1;
            }
        }
    }
    if busy >= MAX_TASKS {
        return;
    }
    // What each chunk wants now, nearest first.
    let focus = rig.focus;
    let mut order: Vec<(f32, usize)> = st.chunks.iter().enumerate().map(|(k, c)| (chunk_dist(c.x0, c.y0, focus), k)).collect();
    order.sort_by(|a, b| a.0.total_cmp(&b.0));
    let pool = AsyncComputeTaskPool::get();
    for (d, k) in order {
        if busy >= MAX_TASKS {
            break;
        }
        let c = &mut st.chunks[k];
        let want = want_spacing(d, rig.dist);
        if c.ground_task.is_none() && want != c.spacing {
            let (world, origin, x0, y0) = (st.world.clone(), st.origin, c.x0, c.y0);
            c.ground_task = Some(pool.spawn(async move { (want, chunk_mesh(&world, &origin, x0, y0, want)) }));
            busy += 1;
        }
        if c.tree_task.is_none() {
            if c.trees.is_none() && d < TREES_IN_M {
                let (world, origin, x0, y0) = (st.world.clone(), st.origin, c.x0, c.y0);
                c.tree_task = Some(pool.spawn(async move { tree_mesh(&world, &origin, x0, y0) }));
                busy += 1;
            } else if d > TREES_OUT_M
                && let Some(e) = c.trees.take()
            {
                commands.entity(e).despawn();
            }
        }
    }
}

/// Lakes at their spill level and rivers as ribbons on their water line.
fn spawn_water(commands: &mut Commands, meshes: &mut Assets<Mesh>, materials: &mut Assets<WaterMaterial>, world: &World, origin: &Origin) {
    let water = crate::water::material(materials, Body::Lake);
    let colour = rgb(255, 255, 255);
    let sp = world.params.spacing_m as f32;
    // Lakes: one quad per sample (with a little overlap), at the lake's level.
    let mut lakes = MeshBuilder::default();
    for j in 0..world.n {
        for i in 0..world.n {
            let k = world.idx(i, j);
            let id = world.lake_id[k];
            if id == 0 {
                continue;
            }
            let lvl = world.lakes[id as usize - 1].level_cm as f32 / 100.0 - 0.15;
            let (x, y) = (i as f32 * sp, j as f32 * sp);
            let h = sp * 0.75;
            lakes.quad(
                to3(origin, x - h, y - h, lvl),
                to3(origin, x + h, y - h, lvl),
                to3(origin, x + h, y + h, lvl),
                to3(origin, x - h, y + h, lvl),
                colour,
            );
        }
    }
    if !lakes.pos.is_empty() {
        commands.spawn((Mesh3d(meshes.add(lakes.build())), MeshMaterial3d(water), Water));
    }
    // Rivers: a ribbon along each centre line, as wide as the channel.
    // Where the water falls steeply it is white water, broken and pale.
    let river_mat = crate::water::material(materials, Body::River);
    let rapids_mat = crate::water::material(materials, Body::Rapids);
    let mut rapids = MeshBuilder::default();
    let mut rivers = MeshBuilder::default();
    for r in &world.rivers {
        for w in r.pts.windows(2) {
            let (a, b) = (w[0], w[1]);
            let pa = Vec2::new(a.x as f32, a.y as f32);
            let pb = Vec2::new(b.x as f32, b.y as f32);
            let d = (pb - pa).normalize_or_zero();
            let side = Vec2::new(d.y, -d.x);
            let (wa, wb) = (a.w as f32 / 2.0 + 1.5, b.w as f32 / 2.0 + 1.5);
            // A little past each end so segments overlap at the bends.
            let (pa, pb) = (pa - d * wa * 0.3, pb + d * wb * 0.3);
            let (la, lb) = (a.level_cm as f32 / 100.0 - 0.2, b.level_cm as f32 / 100.0 - 0.2);
            let v = |p: Vec2, h: f32| to3(origin, p.x, p.y, h.max(-0.1));
            let fall = (la - lb) / (pb - pa).length().max(1.0);
            let m = if fall > 0.035 { &mut rapids } else { &mut rivers };
            m.quad(v(pa - side * wa, la), v(pa + side * wa, la), v(pb + side * wb, lb), v(pb - side * wb, lb), colour);
        }
    }
    if !rivers.pos.is_empty() {
        commands.spawn((Mesh3d(meshes.add(rivers.build())), MeshMaterial3d(river_mat), Water));
    }
    if !rapids.pos.is_empty() {
        commands.spawn((Mesh3d(meshes.add(rapids.build())), MeshMaterial3d(rapids_mat), Water));
    }
}

fn chunk_all_sea(world: &World, x0: f32, y0: f32) -> bool {
    let mut all = true;
    let mut y = y0;
    while y <= y0 + CHUNK_M && all {
        let mut x = x0;
        while x <= x0 + CHUNK_M {
            if world.height_f32(x, y) > -8.0 {
                all = false;
                break;
            }
            x += 32.0;
        }
        y += 32.0;
    }
    all
}

/// Bilinear-smoothed value noise in [-1, 1] for colour variation (render only).
fn smooth_noise(seed: u64, x: f32, y: f32, wl: f32) -> f32 {
    let (gx, gy) = ((x / wl).floor(), (y / wl).floor());
    let (fx, fy) = (x / wl - gx, y / wl - gy);
    let (sx, sy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let l = |i: f32, j: f32| lattice(seed, i as i64, j as i64) as f32 / 32_768.0;
    let top = l(gx, gy) + (l(gx + 1.0, gy) - l(gx, gy)) * sx;
    let bot = l(gx, gy + 1.0) + (l(gx + 1.0, gy + 1.0) - l(gx, gy + 1.0)) * sx;
    top + (bot - top) * sy
}

/// Ground class with a warped lookup, so class edges are organic rather than
/// following the 16 m storage grid.
pub fn warped_ground(world: &World, x: f32, y: f32) -> Ground {
    let seed = world.params.seed;
    let wx = x + 11.0 * smooth_noise(seed ^ 0xA1, x, y, 37.0) + 4.0 * smooth_noise(seed ^ 0xA3, x, y, 9.0);
    let wy = y + 11.0 * smooth_noise(seed ^ 0xA2, x, y, 37.0) + 4.0 * smooth_noise(seed ^ 0xA4, x, y, 9.0);
    world.ground_at_m(wx as i64, wy as i64)
}

/// Colour of the ground at a point: the class colours of the four nearest
/// (warped) samples, blended bilinearly so there are no stair-steps. Also
/// how much of the point is ploughland and how much is town, for the
/// shader's furrows and cobbles.
fn ground_color(world: &World, x: f32, y: f32, h: f32, slope: f32) -> ([f32; 4], [f32; 2]) {
    let sp = 8.0;
    let (gx, gy) = ((x / sp).floor() * sp, (y / sp).floor() * sp);
    let (tx, ty) = ((x - gx) / sp, (y - gy) / sp);
    let mut out = [0.0f32; 4];
    let mut kind = [0.0f32; 2];
    for (ox, oy, w) in [(0.0, 0.0, (1.0 - tx) * (1.0 - ty)), (sp, 0.0, tx * (1.0 - ty)), (0.0, sp, (1.0 - tx) * ty), (sp, sp, tx * ty)] {
        let g = warped_ground(world, gx + ox, gy + oy);
        let c = class_color(world, g, x, y, h, slope);
        for k in 0..3 {
            out[k] += c[k] * w;
        }
        match g {
            Ground::Field => kind[0] += w,
            Ground::Town => kind[1] += w,
            _ => {}
        }
    }
    out[3] = 1.0;
    (out, kind)
}

fn class_color(world: &World, g: Ground, x: f32, y: f32, h: f32, slope: f32) -> [f32; 4] {
    let seed = world.params.seed;
    let n = 0.65 * smooth_noise(seed ^ 0xC0, x, y, 90.0) + 0.35 * smooth_noise(seed ^ 0xC2, x, y, 31.0);
    let fine = smooth_noise(seed ^ 0xC1, x, y, 7.0);
    let v = 1.0 + 0.06 * n + 0.04 * fine;
    let mix = |a: [f32; 4], b: [f32; 4], t: f32| {
        let t = t.clamp(0.0, 1.0);
        [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t, 1.0]
    };
    let mut c = match g {
        Ground::Sea => mix(rgb(196, 180, 136), rgb(70, 92, 86), (-h / 12.0).clamp(0.0, 1.0)),
        Ground::Beach => rgb(204, 190, 146),
        Ground::River => rgb(58, 92, 100),
        Ground::Marsh => mix(rgb(92, 104, 70), rgb(70, 84, 72), fine * 0.5 + 0.5),
        Ground::Rock => rgb(128, 120, 108),
        Ground::Forest => rgb(52, 72, 38),
        Ground::Town => rgb(150, 140, 118),
        Ground::Field => {
            // Patchwork strips: wheat, barley, fallow, pasture, ploughed.
            let cell = mix64(seed ^ ((x / 70.0) as i64 as u64).wrapping_mul(31) ^ ((y / 42.0) as i64 as u64).wrapping_mul(1_000_003));
            [rgb(196, 170, 92), rgb(168, 160, 88), rgb(122, 138, 70), rgb(112, 132, 62), rgb(124, 96, 66)][(cell % 5) as usize]
        }
        Ground::Road | Ground::Grass => {
            let lush = rgb(66, 104, 44);
            let dry = rgb(112, 124, 60);
            mix(lush, dry, 0.5 + 0.6 * n + (h - 40.0) / 300.0)
        }
        Ground::Lake => rgb(70, 92, 80),
        Ground::Swamp => mix(rgb(58, 76, 52), rgb(74, 84, 60), fine * 0.5 + 0.5),
        Ground::Pasture => {
            // Hedged paddocks: each a slightly different green.
            let cell = mix64(seed ^ 0x9A5 ^ ((x / 90.0) as i64 as u64).wrapping_mul(31) ^ ((y / 75.0) as i64 as u64).wrapping_mul(1_000_003));
            [rgb(84, 122, 52), rgb(96, 132, 58), rgb(78, 114, 50), rgb(104, 134, 64)][(cell % 4) as usize]
        }
        Ground::Orchard => mix(rgb(86, 116, 50), rgb(98, 120, 58), fine * 0.5 + 0.5),
        Ground::Heath => mix(rgb(124, 104, 82), rgb(104, 92, 74), 0.5 + 0.5 * n),
        Ground::Alpine => mix(rgb(128, 130, 104), rgb(150, 146, 130), 0.5 + 0.5 * fine),
        Ground::Bridge | Ground::Ford => rgb(110, 102, 86),
        Ground::Fort => rgb(110, 124, 70),
    };
    // Steep ground shows earth and rock through the flock.
    if slope > 0.35 && !matches!(g, Ground::Sea | Ground::River | Ground::Lake) {
        c = mix(c, rgb(120, 104, 84), (slope - 0.35) * 2.5);
    }
    [c[0] * v, c[1] * v, c[2] * v, 1.0]
}

fn chunk_mesh(world: &World, origin: &Origin, x0: f32, y0: f32, sp: f32) -> Mesh {
    let m = (CHUNK_M / sp) as usize;
    let side = m + 1;
    let mut pos = Vec::with_capacity(side * side + 4 * side);
    let mut nrm = Vec::with_capacity(pos.capacity());
    let mut col = Vec::with_capacity(pos.capacity());
    let mut uv = Vec::with_capacity(pos.capacity());
    for j in 0..side {
        for i in 0..side {
            let x = x0 + i as f32 * sp;
            let y = y0 + j as f32 * sp;
            let h = world.height_f32(x, y);
            let e = sp.max(2.0);
            let dx = world.height_f32(x + e, y) - world.height_f32(x - e, y);
            let dy = world.height_f32(x, y + e) - world.height_f32(x, y - e);
            // World (x east, y north) → Bevy (x, up, -z): normal = (-dh/dx, 1, dh/dy).
            let n = Vec3::new(-dx / (2.0 * e), 1.0, dy / (2.0 * e)).normalize();
            let slope = (1.0 - n.y * n.y).sqrt() / n.y.max(0.05);
            pos.push(to3(origin, x, y, h).to_array());
            nrm.push(n.to_array());
            let (c, kind) = ground_color(world, x, y, h, slope);
            col.push(c);
            uv.push(kind);
        }
    }
    let mut idx = Vec::with_capacity(m * m * 6 + 4 * m * 6);
    for j in 0..m {
        for i in 0..m {
            let a = (j * side + i) as u32;
            let b = a + 1;
            let c = a + side as u32;
            let d = c + 1;
            // Bevy: +X east, -Z north. Counter-clockwise seen from above.
            idx.extend_from_slice(&[a, b, d, a, d, c]);
        }
    }
    // Skirts: drop each edge 6 m so LOD cracks never show the sky.
    let edges: [Vec<usize>; 4] = [
        (0..side).collect(),                                 // south
        (0..side).map(|i| (side - 1) * side + i).rev().collect(), // north
        (0..side).map(|j| j * side).rev().collect(),         // west
        (0..side).map(|j| j * side + side - 1).collect(),     // east
    ];
    for edge in edges {
        let start = pos.len() as u32;
        for &k in &edge {
            let p = pos[k];
            pos.push([p[0], p[1] - 6.0, p[2]]);
            nrm.push(nrm[k]);
            col.push(col[k]);
            uv.push(uv[k]);
        }
        for s in 0..edge.len() - 1 {
            let a = edge[s] as u32;
            let b = edge[s + 1] as u32;
            let a2 = start + s as u32;
            let b2 = a2 + 1;
            // Double-sided so winding never matters for skirts.
            idx.extend_from_slice(&[a, a2, b, b, a2, b2, a, b, a2, b, b2, a2]);
        }
    }
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, nrm)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, col)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
        .with_inserted_indices(Indices::U32(idx))
}

/// Chaikin smoothing so A* zigzags read as country lanes.
fn chaikin(p: &[Vec2], iters: u32) -> Vec<Vec2> {
    let mut v = p.to_vec();
    for _ in 0..iters {
        if v.len() < 3 {
            return v;
        }
        let mut out = vec![v[0]];
        for w in v.windows(2) {
            out.push(w[0].lerp(w[1], 0.25));
            out.push(w[0].lerp(w[1], 0.75));
        }
        out.push(*v.last().unwrap());
        v = out;
    }
    v
}

fn spawn_roads(commands: &mut Commands, meshes: &mut Assets<Mesh>, mat: &Handle<StandardMaterial>, world: &World, origin: &Origin) {
    let mut mb = MeshBuilder::default();
    // history: the road hierarchy, from foot trails to the capital's highway,
    // each with its width and surface; verges on the cart roads.
    use rl_world::{Surface, WayKind};
    let verge = rgb(122, 112, 74);
    let mut lines: Vec<(&Vec<rl_core::V2>, f32, [f32; 4], u32, bool)> = Vec::new();
    for w in &world.ways {
        let colour = match w.kind.surface() {
            Surface::Earth => rgb(128, 112, 80),
            Surface::Dirt => rgb(150, 122, 86),
            Surface::Gravel => rgb(166, 150, 120),
            Surface::Cobbles => rgb(132, 124, 112),
            Surface::Setts => rgb(176, 164, 140),
        };
        let smooth = match w.kind {
            WayKind::Street => 0,
            WayKind::Trail | WayKind::Path | WayKind::Track => 2,
            _ => 3,
        };
        lines.push((&w.pts, w.kind.width_m() / 2.0, colour, smooth, w.kind >= WayKind::Lane && w.kind != WayKind::Street));
    }
    for (road, half_w, colour, smooth, has_verge) in lines {
        let pts: Vec<Vec2> = road.iter().map(|p| Vec2::new(p.x.to_num(), p.y.to_num())).collect();
        let pts = chaikin(&pts, smooth);
        // Resample every ~6 m and drape on the ground (or lay on a bridge deck).
        let mut dense = vec![];
        for w in pts.windows(2) {
            let n = ((w[1] - w[0]).length() / 6.0).ceil().max(1.0) as usize;
            for s in 0..n {
                dense.push(w[0].lerp(w[1], s as f32 / n as f32));
            }
        }
        if let Some(l) = pts.last() {
            dense.push(*l);
        }
        let deck = |q: Vec2| {
            world
                .bridges
                .iter()
                .filter(|b| Vec2::new(b.x as f32, b.y as f32).distance(q) < b.len_m as f32 / 2.0 + 6.0)
                .map(|b| b.deck_cm as f32 / 100.0)
                .fold(f32::MIN, f32::max)
        };
        for w in dense.windows(2) {
            let dir = (w[1] - w[0]).normalize_or_zero();
            let side = Vec2::new(dir.y, -dir.x);
            let layers: &[(f32, [f32; 4], f32)] = if has_verge { &[(half_w + 1.6, verge, 0.12), (half_w, colour, 0.2)] } else { &[(half_w, colour, 0.16)] };
            for &(half, c, lift) in layers {
                let corner = |p: Vec2, s: f32| {
                    let q = p + side * s;
                    to3(origin, q.x, q.y, world.height_f32(q.x, q.y).max(0.3).max(deck(p) + 0.05) + lift)
                };
                let (a, b) = (corner(w[0], -half), corner(w[0], half));
                let (c2, d) = (corner(w[1], half), corner(w[1], -half));
                mb.quad(a, b, c2, d, c);
                mb.quad(a, d, c2, b, c);
            }
        }
    }
    if !mb.pos.is_empty() {
        commands.spawn((Mesh3d(meshes.add(mb.build())), MeshMaterial3d(mat.clone())));
    }
}

/// The trees of one chunk as one mesh (None if it has none).
fn tree_mesh(world: &World, origin: &Origin, x0: f32, y0: f32) -> Option<Mesh> {
    let step = 9.0f32;
    let seed = world.params.seed ^ 0x7EE5;
    let mut mb = MeshBuilder::default();
    let n = (CHUNK_M / step) as i64;
    for j in 0..n {
        for i in 0..n {
            let gx = (x0 / step) as i64 + i;
            let gy = (y0 / step) as i64 + j;
            let h0 = mix64(seed ^ (gx as u64).wrapping_mul(0x9E37_79B9) ^ (gy as u64).wrapping_mul(0xC2B2_AE35));
            let jx = (h0 & 0xff) as f32 / 255.0 - 0.5;
            let jy = ((h0 >> 8) & 0xff) as f32 / 255.0 - 0.5;
            let x = (gx as f32 + 0.5 + jx * 0.9) * step;
            let y = (gy as f32 + 0.5 + jy * 0.9) * step;
            let g = warped_ground(world, x, y);
            let keep = match g {
                Ground::Forest => (h0 >> 16) % 100 < 82,
                Ground::Swamp => (h0 >> 16) % 100 < 45,
                Ground::Orchard => true,
                Ground::Alpine => (h0 >> 16) % 1000 < 25,
                Ground::Heath => (h0 >> 16) % 1000 < 12,
                Ground::Grass | Ground::Pasture => (h0 >> 16) % 1000 < 9, // lone trees
                Ground::Field => (h0 >> 16) % 1000 < 3,
                _ => false,
            };
            if !keep {
                continue;
            }
            let h = world.height_f32(x, y);
            let first = mb.pos.len();
            if g == Ground::Orchard {
                // Fruit trees in rows on the grid itself, small and round.
                let (ox, oy) = ((gx as f32 + 0.5) * step, (gy as f32 + 0.5) * step);
                let oh = world.height_f32(ox, oy);
                let base = to3(origin, ox, oy, oh - 0.1);
                mb.cuboid(&Transform::from_translation(base), Vec3::new(0.0, 0.9, 0.0), Vec3::new(0.15, 0.9, 0.15), rgb(84, 62, 44));
                let bloom = if (h0 >> 50).is_multiple_of(5) { rgb(120, 128, 60) } else { rgb(82, 116, 50) };
                mb.blob(base + Vec3::Y * 2.6, Vec3::new(1.9, 1.5, 1.9), 0.0, bloom);
                bend(&mut mb, first, base.y, 4.2);
                continue;
            }
            let base = to3(origin, x, y, h - 0.2);
            let scale = 0.75 + ((h0 >> 24) & 0xff) as f32 / 255.0 * 0.6;
            let rot = ((h0 >> 32) & 0xff) as f32 / 40.0;
            let tone = 0.85 + ((h0 >> 40) & 0xff) as f32 / 255.0 * 0.3;
            let tint = |c: [f32; 4]| [c[0] * tone, c[1] * tone, c[2] * tone, 1.0];
            mb.cuboid(&Transform::from_translation(base), Vec3::new(0.0, 2.0 * scale, 0.0), Vec3::new(0.25, 2.0 * scale, 0.25), rgb(84, 62, 44));
            // Conifers take over with height; alders stand dark in the swamps.
            let conifer_odds = (2.0 + (h - 150.0) / 60.0).clamp(1.0, 12.0) as u64;
            if g == Ground::Swamp {
                let c = tint(rgb(52, 76, 44));
                mb.blob(base + Vec3::Y * 5.0 * scale, Vec3::new(3.2, 3.6, 3.2) * scale, rot, c);
            } else if g == Ground::Alpine || (h0 >> 48) % 12 < conifer_odds {
                // Conifer: stacked bottle-brush cones.
                let c = tint(rgb(38, 70, 44));
                mb.cone(base + Vec3::Y * 2.0 * scale, 3.6 * scale, 7.5 * scale, 7, rot, c);
                mb.cone(base + Vec3::Y * 6.0 * scale, 2.6 * scale, 6.0 * scale, 7, rot + 0.4, c);
            } else {
                let c = tint(rgb(70, 104, 48));
                mb.blob(base + Vec3::Y * 7.5 * scale, Vec3::new(4.6, 4.2, 4.6) * scale, rot, c);
            }
            bend(&mut mb, first, base.y, 12.0 * scale);
        }
    }
    if mb.pos.is_empty() { None } else { Some(mb.build()) }
}

/// graphics: mark how far up its tree each vertex since `first` is, in the
/// vertex alpha, for the wind in `foliage.wesl`: 0 at the foot, 1 at `tall`.
fn bend(mb: &mut MeshBuilder, first: usize, foot: f32, tall: f32) {
    for k in first..mb.pos.len() {
        mb.col[k][3] = ((mb.pos[k][1] - foot) / tall).clamp(0.0, 1.0);
    }
}
