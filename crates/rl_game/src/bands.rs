//! Zoom bands: one battlefield read three ways as the camera climbs.
//!
//! * Figures (under 600 m): every man, instanced and marching.
//! * Blocks (600 m up): each battalion as a painted block sized to where its
//!   men actually stand, like a wargamer's unit base; routing units go pale.
//! * Map (from 1.5 km, full by 3 km, by camera height): the ground turns
//!   into a hand-drawn survey map of about 1810 (laid paper, watercolour
//!   washes, hachured relief, inked woods and coasts, carmine towns, drawn
//!   unlit), and blocks grow so they stay readable.
//!
//! Every band is drawn from the same sim state; nothing here feeds back.

use crate::{AppState, GameSet, Origin, camera::CamRig, sim_bridge::SimRes, to3, units};
use bevy::{
    asset::embedded_asset,
    pbr::{ExtendedMaterial, MaterialExtension},
    prelude::*,
    render::render_resource::AsBindGroup,
    shader::ShaderRef,
};
use rl_sim::{Arm, Morale, SoldierState};

pub struct BandsPlugin;

impl Plugin for BandsPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "ground.wesl");
        app.add_plugins(MaterialPlugin::<GroundMaterial>::default())
            .add_systems(OnEnter(AppState::Battle), setup)
            .add_systems(Update, (spawn_blocks, pick_band, sync_blocks).chain().in_set(GameSet::Present).after(crate::camera::camera_control));
    }
}

pub const FIGURES_MAX_M: f32 = 600.0;
pub const MAP_FROM_M: f32 = 1_500.0;
pub const MAP_FULL_M: f32 = 3_000.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Band {
    Figures,
    Blocks,
    Map,
}

impl Band {
    pub fn name(self) -> &'static str {
        match self {
            Band::Figures => "figures",
            Band::Blocks => "blocks",
            Band::Map => "map",
        }
    }
}

pub fn band_for(dist: f32) -> Band {
    if dist < FIGURES_MAX_M {
        Band::Figures
    } else if dist < MAP_FROM_M {
        Band::Blocks
    } else {
        Band::Map
    }
}

/// How far the ground has turned into the survey map, 0..1. It follows the
/// camera's height more than its distance: a long low look across the
/// country from a hill stays a landscape, while the same distance looking
/// down is the map on the table.
pub fn map_blend(rig: &CamRig) -> f32 {
    let eff = rig.dist * (rig.pitch.sin() / 0.8).clamp(0.5, 1.0);
    smoothstep(MAP_FROM_M, MAP_FULL_M, eff)
}

/// The band in force (None until the first frame applies one).
#[derive(Resource, Default)]
pub struct ZoomBand(pub Option<Band>);

/// Survey-map parameters for the ground shader.
#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
pub struct Survey {
    /// x: map blend 0..1, y: contour interval (m), z: line width (px).
    #[uniform(100)]
    pub map: Vec4,
    /// terrain: x snow cover 0..1, y wetness 0..1, z snowline (m), w rain 0..1.
    #[uniform(101)]
    pub weather: Vec4,
    /// xy: the render origin in world metres, so the shader can find
    /// field and town patterns in world space.
    #[uniform(102)]
    pub origin: Vec4,
    /// graphics: clouds, sun and wind (see `clouds::SkyState::uniforms`).
    #[uniform(103)]
    pub sky: Vec4,
    #[uniform(104)]
    pub sun: Vec4,
    #[uniform(105)]
    pub wind: Vec4,
    /// The staff map laid over the ground (see `overlay.rs`): x0, y0, size
    /// of the square it covers (world metres), and its strength 0..1.
    #[uniform(106)]
    pub overlay_rect: Vec4,
    #[texture(107)]
    #[sampler(108)]
    pub overlay: Option<Handle<Image>>,
}

impl MaterialExtension for Survey {
    fn fragment_shader() -> ShaderRef {
        "embedded://ridgeline_game/ground.wesl".into()
    }
}

pub type GroundMaterial = ExtendedMaterial<StandardMaterial, Survey>;

/// The ground's material, so the band can blend it.
#[derive(Resource)]
pub struct Ground(pub Handle<GroundMaterial>);

pub fn ground_material(materials: &mut Assets<GroundMaterial>) -> Handle<GroundMaterial> {
    materials.add(GroundMaterial {
        base: StandardMaterial { base_color: Color::WHITE, perceptual_roughness: 0.93, reflectance: 0.18, ..default() },
        extension: Survey { map: Vec4::new(0.0, 10.0, 1.2, 0.0), weather: Vec4::new(0.0, 0.0, 10_000.0, 0.0), origin: Vec4::ZERO, ..default() },
    })
}

#[derive(Component)]
struct Block(u32);

/// The block mesh, and how many battalions have blocks.
#[derive(Resource)]
struct BlockCube(Handle<Mesh>, usize);

/// A block for every battalion that has none (new regiments in a campaign).
fn spawn_blocks(mut commands: Commands, s: Res<SimRes>, look: Res<BlockLook>, mut cube: ResMut<BlockCube>) {
    for b in &s.sim.bns[cube.1..] {
        commands.spawn((
            Block(b.id),
            Mesh3d(cube.0.clone()),
            MeshMaterial3d(look.steady[b.side.idx()][arm_idx(b.kind)].clone()),
            Transform::default(),
            Visibility::Hidden,
        ));
    }
    cube.1 = s.sim.bns.len();
}

#[derive(Resource)]
struct BlockLook {
    /// [side][arm] steady, then routing.
    steady: [[Handle<StandardMaterial>; 3]; 2],
    routing: [Handle<StandardMaterial>; 2],
}

fn arm_idx(a: Arm) -> usize {
    match a {
        Arm::Infantry => 0,
        Arm::Cavalry => 1,
        Arm::Artillery => 2,
    }
}

fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>, s: Res<SimRes>) {
    let mut paint = |r: f32, g: f32, b: f32| {
        materials.add(StandardMaterial { base_color: Color::srgb(r, g, b), perceptual_roughness: 0.6, ..default() })
    };
    // French blue, Allied red; horse lighter, guns darker.
    let look = BlockLook {
        steady: [
            [paint(0.16, 0.26, 0.62), paint(0.30, 0.45, 0.80), paint(0.10, 0.14, 0.36)],
            [paint(0.66, 0.12, 0.12), paint(0.85, 0.32, 0.26), paint(0.38, 0.08, 0.08)],
        ],
        routing: [paint(0.62, 0.66, 0.78), paint(0.82, 0.66, 0.64)],
    };
    let _ = &s;
    commands.insert_resource(BlockCube(meshes.add(Cuboid::new(1.0, 1.0, 1.0)), 0));
    commands.insert_resource(look);
    commands.init_resource::<ZoomBand>();
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn pick_band(
    rig: Res<CamRig>,
    mut band: ResMut<ZoomBand>,
    ground: Option<Res<Ground>>,
    mut grounds: ResMut<Assets<GroundMaterial>>,
    mut figs: Query<&mut Visibility, With<units::Hidable>>,
) {
    let want = band_for(rig.dist);
    // The ground blends continuously; only touch it when it moves.
    if let Some(g) = ground {
        let t = map_blend(&rig);
        let interval = if rig.dist > 6_000.0 { 20.0 } else { 10.0 };
        // The map's symbols (a wood's trees, the hachure rows) keep about
        // the same size on the screen, in steps so they don't crawl.
        let symbol = 25.0 * 2f32.powf((rig.dist * 0.012 / 25.0).max(1.0).log2().round());
        if let Some(m) = grounds.get(&g.0)
            && ((m.extension.map.x - t).abs() > 0.01 || m.extension.map.y != interval || m.extension.map.w != symbol)
            && let Some(mut m) = grounds.get_mut(&g.0)
        {
            m.extension.map.x = t;
            m.extension.map.y = interval;
            m.extension.map.w = symbol;
        }
    }
    if band.0 == Some(want) {
        return;
    }
    let men = if want == Band::Figures { Visibility::Inherited } else { Visibility::Hidden };
    for mut v in &mut figs {
        *v = men;
    }
    band.0 = Some(want);
}

fn sync_blocks(
    s: Res<SimRes>,
    origin: Res<Origin>,
    rig: Res<CamRig>,
    band: Res<ZoomBand>,
    look: Res<BlockLook>,
    mut blocks: Query<(&Block, &mut Transform, &mut Visibility, &mut MeshMaterial3d<StandardMaterial>)>,
) {
    let figures = band.0.is_none_or(|b| b == Band::Figures);
    let sim = &s.sim;
    let w = &sim.world;
    // Grow with distance so a battalion never shrinks below a few pixels.
    let grow = (rig.dist / MAP_FROM_M).max(1.0);
    for (blk, mut tr, mut vis, mut mat) in &mut blocks {
        let b = &sim.bns[blk.0 as usize];
        // Close in, men are drawn as figures; aggregates are blocks at every zoom.
        let shown = b.alive > 0 && (!figures || b.aggregated) && s.shown(b.id);
        vis.set_if_neq(if shown { Visibility::Inherited } else { Visibility::Hidden });
        if !shown {
            continue;
        }
        let want = if b.morale == Morale::Routing {
            &look.routing[b.side.idx()]
        } else {
            &look.steady[b.side.idx()][arm_idx(b.kind)]
        };
        if mat.0 != *want {
            mat.0 = want.clone();
        }
        let width_min = if figures { 1.0 } else { grow };
        // A column on the road: a long block from its tail to its head.
        if let Some((tail, head)) = sim.column_ends(blk.0 as usize) {
            let ((tx, ty), (hx, hy)) = (tail.to_f32(), head.to_f32());
            let len = ((hx - tx).powi(2) + (hy - ty).powi(2)).sqrt().max(20.0);
            let (dx, dy) = if len > 20.0 { ((hx - tx) / len, (hy - ty) / len) } else { b.facing.to_f32() };
            let (cx, cy) = ((hx + tx) / 2.0, (hy + ty) / 2.0);
            let height = 2.0 * width_min;
            tr.translation = to3(&origin, cx, cy, w.height_f32(cx, cy).max(0.0) + height / 2.0);
            tr.rotation = Transform::IDENTITY.looking_to(Vec3::new(dx, 0.0, -dy).normalize_or(Vec3::NEG_Z), Vec3::Y).rotation;
            tr.scale = Vec3::new(8.0 * width_min, height, len);
            continue;
        }
        let (px, py) = b.pos.to_f32();
        let (fx, fy) = b.facing.to_f32();
        // An aggregate off the road: its formation's footprint (its men's
        // positions are not kept up to date).
        if b.aggregated {
            let (wd, dp) = match b.formation {
                rl_sim::Formation::Line => (b.slots.line_frontage().to_num::<f32>(), 8.0),
                _ => (40.0, 60.0),
            };
            let height = 2.0 * width_min;
            tr.translation = to3(&origin, px, py, w.height_f32(px, py).max(0.0) + height / 2.0);
            tr.rotation = Transform::IDENTITY.looking_to(Vec3::new(fx, 0.0, -fy).normalize_or(Vec3::NEG_Z), Vec3::Y).rotation;
            tr.scale = Vec3::new(wd * width_min, height, dp * width_min);
            continue;
        }
        let (rx, ry) = (fy, -fx);
        // Where the standing men are, in the battalion's own frame.
        let (mut f0, mut f1, mut r0, mut r1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for k in b.first as usize..(b.first + b.men) as usize {
            if sim.soldiers.state[k] != SoldierState::Ok {
                continue;
            }
            let (x, y) = sim.soldiers.pos[k].to_f32();
            let (dx, dy) = (x - px, y - py);
            let f = dx * fx + dy * fy;
            let r = dx * rx + dy * ry;
            (f0, f1, r0, r1) = (f0.min(f), f1.max(f), r0.min(r), r1.max(r));
        }
        if f0 > f1 {
            tr.scale = Vec3::ZERO;
            continue;
        }
        let (fm, rm) = ((f0 + f1) / 2.0, (r0 + r1) / 2.0);
        let (cx, cy) = (px + fx * fm + rx * rm, py + fy * fm + ry * rm);
        let width = (r1 - r0 + 3.0).max(6.0) * grow;
        let depth = (f1 - f0 + 3.0).max(8.0) * grow;
        let height = 2.0 * grow;
        tr.translation = to3(&origin, cx, cy, w.height_f32(cx, cy) + height / 2.0);
        tr.rotation = Transform::IDENTITY.looking_to(Vec3::new(fx, 0.0, -fy).normalize_or(Vec3::NEG_Z), Vec3::Y).rotation;
        tr.scale = Vec3::new(width, height, depth);
    }
}
