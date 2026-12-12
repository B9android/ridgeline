//! graphics: clouds and their shadows, and the wind in the trees.
//!
//! The clouds are low-poly puffs at about 700 m, one or none to each cell
//! of a 420 m grid that drifts with the wind; how many cells hold a cloud
//! follows the sky (a few on a clear day, nearly all under overcast). The
//! same field, written again in the shaders (`cloud_cover`), darkens the
//! ground, the figures and the trees where a cloud stands between them and
//! the sun, so the shadows sail across the country under the clouds. The
//! puffs fade out as the camera climbs toward them, and the shadows fade on
//! the paper map.
//!
//! The trees sway in the wind: each tree's vertex alpha says how far up the
//! tree it is (see `terrain::tree_mesh`), and `foliage.wesl` bends the tree
//! by that, in gusts that roll across the woods.
//!
//! Render only: reads the sim's sky and wind, never writes.

use crate::{AppState, GameSet, Origin, camera::CamRig, meshes::MeshBuilder, sim_bridge::SimRes, sky::Sun};
use bevy::{
    asset::embedded_asset,
    pbr::{ExtendedMaterial, MaterialExtension},
    prelude::*,
    render::render_resource::AsBindGroup,
    shader::ShaderRef,
};
use rl_sim::weather::Sky;

pub struct CloudsPlugin;

impl Plugin for CloudsPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "foliage.wesl");
        embedded_asset!(app, "foliage_prepass.wesl");
        app.add_plugins(MaterialPlugin::<FoliageMaterial>::default())
            .init_resource::<SkyState>()
            .add_systems(OnEnter(AppState::Battle), setup)
            .add_systems(Update, (drift, place_clouds, push_uniforms).chain().in_set(GameSet::Present).after(crate::sky::update_sun));
    }
}

/// Side of a cloud cell, metres. Must match `cloud_cover` in the shaders.
pub const CELL_M: f32 = 420.0;
/// Height of the cloud base above sea level, metres.
pub const BASE_M: f32 = 700.0;
/// Cells drawn each way from the one over the camera's focus.
const REACH: i32 = 6;

pub fn cloud_hash(i: i32, j: i32) -> u32 {
    let mut x = (i as u32).wrapping_mul(0x9E37_79B9) ^ (j as u32).wrapping_mul(0x85EB_CA6B);
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^ (x >> 12)
}

/// The cloud in cell (i, j), if there is one at this cover: centre in
/// cloud-field metres and radius.
pub fn cloud_in(i: i32, j: i32, cover: f32) -> Option<(Vec2, f32, u32)> {
    let h = cloud_hash(i, j);
    if (h & 0xffff) as f32 / 65536.0 >= cover {
        return None;
    }
    let jit = Vec2::new(((h >> 16) & 0xff) as f32, (h >> 24) as f32) / 255.0;
    let centre = (Vec2::new(i as f32, j as f32) + Vec2::splat(0.2) + 0.6 * jit) * CELL_M;
    let h2 = cloud_hash((h & 0x7fff_ffff) as i32, 7);
    // A heavier sky has bigger clouds, merging into a deck.
    let r = CELL_M * (0.34 + 0.24 * (h2 & 0xff) as f32 / 255.0) * (0.8 + 0.6 * cover * cover);
    Some((centre, r, h2))
}

/// How much of the sky over point `q` (cloud-field metres) is cloud, 0..1.
#[cfg_attr(not(test), allow(dead_code))]
pub fn cover(q: Vec2, cover: f32) -> f32 {
    let cell = (q / CELL_M).floor();
    let mut d = 0.0f32;
    for dj in -1..=1 {
        for di in -1..=1 {
            if let Some((c, r, _)) = cloud_in(cell.x as i32 + di, cell.y as i32 + dj, cover) {
                let t = ((q.distance(c) - r) / (r * 0.45 - r)).clamp(0.0, 1.0);
                d = d.max(t * t * (3.0 - 2.0 * t));
            }
        }
    }
    d
}

/// Share of the sky's cells that hold a cloud, and how dark their shadows
/// are, for each sky. Under a full overcast the light is already diffuse,
/// so the shadows are faint.
pub fn sky_cover(sky: Sky) -> (f32, f32) {
    match sky {
        Sky::Clear => (0.16, 0.5),
        Sky::Cloudy => (0.5, 0.55),
        Sky::Overcast => (0.92, 0.22),
        Sky::Rain => (0.96, 0.18),
        Sky::Storm => (1.0, 0.2),
        Sky::Snow => (0.92, 0.15),
        Sky::Fog => (0.3, 0.0),
    }
}

/// The sky as the shaders see it, eased toward the sim's weather.
#[derive(Resource)]
pub struct SkyState {
    /// How far the cloud field has drifted, metres (wrapped).
    pub offset: Vec2,
    pub cover: f32,
    pub strength: f32,
    /// Wind, world x/y metres a second (clouds aloft run faster).
    pub wind: Vec2,
    /// 0 clear .. 1 storm: greyer, heavier cloud.
    pub grey: f32,
    /// Toward the sun (or moon) in render space.
    pub sun: Vec3,
}

impl Default for SkyState {
    fn default() -> Self {
        SkyState { offset: Vec2::ZERO, cover: 0.16, strength: 0.5, wind: Vec2::new(2.0, 0.5), grey: 0.0, sun: Vec3::Y }
    }
}

impl SkyState {
    /// The three uniforms every shader with cloud shadows takes: sky, sun, wind.
    pub fn uniforms(&self, origin: &Origin, map: f32) -> [Vec4; 3] {
        let shift = Vec2::new(origin.x, origin.y) - self.offset;
        let speed = self.wind.length();
        let dir = self.wind.normalize_or(Vec2::X);
        [
            Vec4::new(shift.x, shift.y, self.cover, BASE_M),
            self.sun.extend(self.strength * (1.0 - map)),
            Vec4::new(dir.x, -dir.y, speed, 0.0),
        ]
    }
}

/// Foliage: the flat-shaded trees, bending in the wind under cloud shadows.
#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
pub struct Sway {
    #[uniform(100)]
    pub sky: Vec4,
    #[uniform(101)]
    pub sun: Vec4,
    /// xy: wind direction (render x, z), z: speed m/s.
    #[uniform(102)]
    pub wind: Vec4,
}

impl MaterialExtension for Sway {
    fn vertex_shader() -> ShaderRef {
        "embedded://ridgeline_game/foliage.wesl".into()
    }
    fn prepass_vertex_shader() -> ShaderRef {
        "embedded://ridgeline_game/foliage_prepass.wesl".into()
    }
}

pub type FoliageMaterial = ExtendedMaterial<StandardMaterial, Sway>;

pub fn foliage_material(mats: &mut Assets<FoliageMaterial>) -> Handle<FoliageMaterial> {
    mats.add(FoliageMaterial {
        base: StandardMaterial { base_color: Color::WHITE, perceptual_roughness: 0.85, double_sided: true, cull_mode: None, ..default() },
        extension: Sway::default(),
    })
}

/// The trees' material, so the wind can reach it.
#[derive(Resource)]
pub struct Foliage(pub Handle<FoliageMaterial>);

#[derive(Component)]
struct Puff(i32, i32);

#[derive(Resource)]
struct PuffKit {
    meshes: [Handle<Mesh>; 4],
    mat: Handle<StandardMaterial>,
}

/// A cloud of unit radius: a flat-bottomed heap of faceted blobs, white
/// above and grey beneath.
fn puff_mesh(seed: u32) -> Mesh {
    let mut m = MeshBuilder::default();
    let mut h = seed;
    let mut next = || {
        h = cloud_hash(h as i32, 91);
        (h & 0xffff) as f32 / 65536.0
    };
    let n = 6 + (seed % 4) as usize;
    for k in 0..n {
        let a = k as f32 / n as f32 * std::f32::consts::TAU + next();
        let d = if k == 0 { 0.0 } else { 0.35 + 0.35 * next() };
        let r = 0.42 + 0.3 * next() - d * 0.25;
        let c = Vec3::new(a.cos() * d, 0.12 + r * 0.25, a.sin() * d);
        m.blob(c, Vec3::new(r, r * 0.55, r), next() * 3.0, [1.0, 1.0, 1.0, 1.0]);
    }
    // Flatten the base, and shade the underside grey.
    for (p, c) in m.pos.iter_mut().zip(m.col.iter_mut()) {
        p[1] = p[1].max(0.0);
        let k = 0.62 + 0.38 * (p[1] / 0.4).clamp(0.0, 1.0);
        *c = [k, k, k * 1.02, 1.0];
    }
    m.build()
}

fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<StandardMaterial>>) {
    let mat = mats.add(StandardMaterial {
        base_color: Color::srgba(1.0, 1.0, 1.0, 0.95),
        alpha_mode: AlphaMode::Blend,
        perceptual_roughness: 1.0,
        reflectance: 0.0,
        emissive: LinearRgba::rgb(0.08, 0.08, 0.09),
        ..default()
    });
    let kit = PuffKit { meshes: [0, 1, 2, 3].map(|k| meshes.add(puff_mesh(17 + k * 31))), mat };
    for dj in -REACH..=REACH {
        for di in -REACH..=REACH {
            commands.spawn((
                Puff(di, dj),
                Mesh3d(kit.meshes[0].clone()),
                MeshMaterial3d(kit.mat.clone()),
                Transform::from_scale(Vec3::ZERO),
                bevy::light::NotShadowCaster,
                bevy::light::NotShadowReceiver,
                DespawnOnExit(AppState::Battle),
            ));
        }
    }
    commands.insert_resource(kit);
}

/// Ease the cloud cover toward the sky and blow the field along.
fn drift(s: Res<SimRes>, time: Res<Time>, mut st: ResMut<SkyState>, sun: Query<&Transform, With<Sun>>) {
    let st = &mut *st;
    let dt = time.delta_secs().min(0.2);
    let sky = s.sim.weather.sky;
    let (cover, strength) = sky_cover(sky);
    let k = 1.0 - (-dt * 0.15).exp();
    st.cover += (cover - st.cover) * k;
    st.strength += (strength - st.strength) * k;
    let grey = match sky {
        Sky::Storm => 1.0,
        Sky::Rain => 0.7,
        Sky::Overcast | Sky::Snow => 0.45,
        _ => 0.0,
    };
    st.grey += (grey - st.grey) * k;
    let (wx, wy) = s.sim.smoke.wind.to_f32();
    let want = Vec2::new(wx, wy);
    let want = if want.length() < 0.3 { Vec2::new(0.6, 0.2) } else { want };
    st.wind += (want - st.wind) * k;
    // Aloft the wind runs faster; the time compression hurries it on too.
    let speed = if s.paused { 0.0 } else { 4.0 * s.speed.clamp(0.5, 20.0) };
    let wind = st.wind;
    st.offset += wind * speed * dt;
    let wrap = CELL_M * 512.0;
    st.offset = Vec2::new(st.offset.x.rem_euclid(wrap), st.offset.y.rem_euclid(wrap));
    if let Ok(t) = sun.single() {
        st.sun = t.translation.normalize_or(Vec3::Y);
        // Moonlight casts fainter cloud shadows.
        if st.sun.y < 0.0 {
            st.sun = Vec3::Y;
        }
    }
}

/// Put a puff over every cell near the camera that holds a cloud.
fn place_clouds(
    st: Res<SkyState>,
    rig: Res<CamRig>,
    origin: Res<Origin>,
    kit: Res<PuffKit>,
    cam: Query<&GlobalTransform, With<Camera3d>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut puffs: Query<(&Puff, &mut Transform, &mut Mesh3d)>,
) {
    let Ok(cam) = cam.single() else { return };
    // Fade out as the camera climbs toward the cloud base, and on the map.
    let map = crate::bands::map_blend(&rig);
    let fade = ((BASE_M - 80.0 - cam.translation().y) / 260.0).clamp(0.0, 1.0) * (1.0 - map);
    let shade = 1.0 - 0.55 * st.grey;
    if let Some(m) = mats.get(&kit.mat)
        && ((m.base_color.alpha() - 0.95 * fade).abs() > 0.01 || (m.base_color.to_srgba().red - shade).abs() > 0.01)
        && let Some(mut m) = mats.get_mut(&kit.mat)
    {
        m.base_color = Color::srgba(shade, shade, shade * 1.03, 0.95 * fade);
    }
    let centre = rig.focus - st.offset;
    let (ci, cj) = ((centre.x / CELL_M).floor() as i32, (centre.y / CELL_M).floor() as i32);
    for (p, mut tr, mut mesh) in &mut puffs {
        let (i, j) = (ci + p.0, cj + p.1);
        let Some((c, r, h)) = (fade > 0.0).then(|| cloud_in(i, j, st.cover)).flatten() else {
            tr.set_if_neq(Transform::from_scale(Vec3::ZERO));
            continue;
        };
        let w = c + st.offset;
        let want = &kit.meshes[(h >> 8) as usize % 4];
        if mesh.0 != *want {
            mesh.0 = want.clone();
        }
        // Thicker, lower and darker as the sky closes in.
        let tall = r * (0.38 + 0.25 * st.grey);
        tr.set_if_neq(Transform {
            translation: crate::to3(&origin, w.x, w.y, BASE_M - 40.0 * st.grey),
            rotation: Quat::from_rotation_y((h & 0xff) as f32 * 0.0245),
            scale: Vec3::new(r * 1.15, tall, r * 1.15),
        });
    }
}

/// Hand the sky to every shader that draws cloud shadows or wind.
fn push_uniforms(
    st: Res<SkyState>,
    origin: Res<Origin>,
    rig: Res<CamRig>,
    ground: Option<Res<crate::bands::Ground>>,
    foliage: Option<Res<Foliage>>,
    mut grounds: ResMut<Assets<crate::bands::GroundMaterial>>,
    mut leaves: ResMut<Assets<FoliageMaterial>>,
    mut figs: ResMut<Assets<crate::units::FigureMaterial>>,
) {
    let [sky, sun, wind] = st.uniforms(&origin, crate::bands::map_blend(&rig));
    if let Some(g) = ground
        && let Some(mut m) = grounds.get_mut(&g.0)
    {
        m.extension.sky = sky;
        m.extension.sun = sun;
        m.extension.wind = wind;
    }
    if let Some(f) = foliage
        && let Some(mut m) = leaves.get_mut(&f.0)
    {
        m.extension = Sway { sky, sun, wind };
    }
    let ids: Vec<_> = figs.ids().collect();
    for id in ids {
        if let Some(mut m) = figs.get_mut(id) {
            m.extension.sky = sky;
            m.extension.sun = sun;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// About the asked-for share of the sky is cloud, and none when clear of it.
    #[test]
    fn cover_follows_the_sky() {
        let share = |c: f32| {
            let n = 4_000;
            (0..n).filter(|k| cover(Vec2::new((k % 63) as f32 * 97.0, (k / 63) as f32 * 89.0), c) > 0.5).count() as f32 / n as f32
        };
        let (clear, cloudy, overcast) = (share(sky_cover(Sky::Clear).0), share(sky_cover(Sky::Cloudy).0), share(sky_cover(Sky::Overcast).0));
        assert!(clear < cloudy && cloudy < overcast, "{clear} {cloudy} {overcast}");
        assert!(clear > 0.02 && clear < 0.2, "clear sky {clear}");
        assert!(overcast > 0.45, "overcast {overcast}");
        assert_eq!(share(0.0), 0.0);
    }

    /// The puffs drawn and the shadow field agree: under each cloud's
    /// centre the field is full cloud.
    #[test]
    fn shadows_lie_under_the_clouds() {
        for j in -5..5 {
            for i in -5..5 {
                if let Some((c, _, _)) = cloud_in(i, j, 0.5) {
                    assert!(cover(c, 0.5) > 0.99);
                }
            }
        }
    }
}
