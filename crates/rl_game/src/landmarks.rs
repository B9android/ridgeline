//! What stands on the land: buildings, bridges, forts and the herds, all
//! drawn from the footprints `rl_world` generates (the same ones the sim
//! reads for cover and line of sight). Merged into one mesh per 512 m chunk
//! so a town is a handful of draws.

use crate::meshes::{MeshBuilder, rgb};
use crate::{Origin, to3};
use bevy::prelude::*;
use rl_core::mix64;
use rl_world::{Building, BuildingKind, FortKind, HerdKind, World};
use std::collections::BTreeMap;
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, TAU};

const CHUNK_M: f32 = 512.0;

/// One mesh builder per 512 m chunk, so far chunks can be culled.
#[derive(Default)]
struct Chunks(BTreeMap<(i32, i32), MeshBuilder>);

impl Chunks {
    fn at(&mut self, x: f32, y: f32) -> &mut MeshBuilder {
        self.0.entry(((x / CHUNK_M) as i32, (y / CHUNK_M) as i32)).or_default()
    }
    fn spawn(self, commands: &mut Commands, meshes: &mut Assets<Mesh>, mat: &Handle<StandardMaterial>) {
        for (_, mb) in self.0 {
            if !mb.pos.is_empty() {
                commands.spawn((Mesh3d(meshes.add(mb.build())), MeshMaterial3d(mat.clone())));
            }
        }
    }
}

/// Windows that light up after dusk: their material's glow follows the sun.
#[derive(Resource)]
pub struct Lamplight(pub Handle<StandardMaterial>);

pub fn spawn_landmarks(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    mat: &Handle<StandardMaterial>,
    world: &World,
    origin: &Origin,
) {
    let mut chunks = Chunks::default();
    // Windows: dark glass, and the ones with someone home, which glow at night.
    let mut dark = Chunks::default();
    let mut lit = Chunks::default();
    for (i, b) in world.buildings.iter().enumerate() {
        let (x, y) = b.centre_m();
        building(chunks.at(x, y), world, origin, b, i as u64);
        windows(dark.at(x, y), lit.at(x, y), world, origin, b, i as u64);
    }
    let glass = materials.add(StandardMaterial {
        base_color: Color::srgb(0.10, 0.12, 0.15),
        perceptual_roughness: 0.15,
        reflectance: 0.6,
        ..default()
    });
    let lamp = materials.add(StandardMaterial {
        base_color: Color::srgb(0.10, 0.12, 0.15),
        perceptual_roughness: 0.15,
        reflectance: 0.6,
        emissive: LinearRgba::BLACK,
        ..default()
    });
    dark.spawn(commands, meshes, &glass);
    lit.spawn(commands, meshes, &lamp);
    commands.insert_resource(Lamplight(lamp));
    for br in &world.bridges {
        bridge(chunks.at(br.x as f32, br.y as f32), world, origin, br);
    }
    for f in &world.forts {
        fort(chunks.at(f.x as f32, f.y as f32), world, origin, f);
    }
    // history: piers and the boats tied up at them; standing stones, holy
    // wells and battle memorials.
    for (i, h) in world.harbours.iter().enumerate() {
        harbour(chunks.at(h.x as f32, h.y as f32), world, origin, h, i as u64);
    }
    for (i, f) in world.features.iter().enumerate() {
        feature_mark(chunks.at(f.x as f32, f.y as f32), world, origin, f, i as u64);
    }
    chunks.spawn(commands, meshes, mat);
    let mut herds = Chunks::default();
    for (i, h) in world.herds.iter().enumerate() {
        let (dx, dy) = (h.x as f32 - origin.x, h.y as f32 - origin.y);
        if dx * dx + dy * dy > 4_000.0f32.powi(2) {
            continue;
        }
        herd(herds.at(h.x as f32, h.y as f32), world, origin, h, i as u64);
    }
    herds.spawn(commands, meshes, mat);
}

/// Frame of a footprint: origin at its centre on the lowest corner's
/// ground, local +X along its long axis, +Y up, +Z across.
fn frame(world: &World, origin: &Origin, b: &Building) -> (Transform, f32) {
    let (x, y) = b.centre_m();
    let (ux, uy) = (b.ux as f32 / 1024.0, b.uy as f32 / 1024.0);
    let (hl, hw) = (b.half_l_dm as f32 / 10.0, b.half_w_dm as f32 / 10.0);
    let mut lo = f32::MAX;
    let mut hi = f32::MIN;
    for (sl, sw) in [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0), (0.0, 0.0)] {
        let h = world.height_f32(x + ux * hl * sl - uy * hw * sw, y + uy * hl * sl + ux * hw * sw);
        lo = lo.min(h);
        hi = hi.max(h);
    }
    let dir = Vec3::new(ux, 0.0, -uy).normalize_or(Vec3::X);
    let t = Transform::from_translation(to3(origin, x, y, lo - 0.3)).with_rotation(Quat::from_rotation_arc(Vec3::X, dir));
    (t, hi - lo + 0.3)
}

/// Doors and sash windows on the long walls, a row per storey. `lit` gets the
/// windows that will glow after dusk.
fn windows(dark: &mut MeshBuilder, lit: &mut MeshBuilder, world: &World, origin: &Origin, b: &Building, id: u64) {
    let storeys_kind = matches!(
        b.kind,
        BuildingKind::House | BuildingKind::Inn | BuildingKind::Townhouse | BuildingKind::Farmhouse | BuildingKind::TownHall | BuildingKind::Barracks
    );
    if !storeys_kind {
        return;
    }
    let (t, base) = frame(world, origin, b);
    let (hl, hw) = (b.half_l_dm as f32 / 10.0, b.half_w_dm as f32 / 10.0);
    let eave = b.eave_dm as f32 / 10.0;
    let r = mix64(world.params.seed ^ 0x51D0 ^ id.wrapping_mul(0x9E37_79B9));
    let n = ((2.0 * hl - 1.6) / 2.4).floor().max(1.0) as i32;
    let step = (2.0 * hl - 1.6) / n as f32;
    let mut k = 0u32;
    for side in [-1.0f32, 1.0] {
        let z = side * (hw + 0.04);
        let mut y = base + 1.5;
        while y + 0.55 < base + eave - 0.2 {
            for i in 0..n {
                let x = -hl + 0.8 + step * (i as f32 + 0.5);
                k += 1;
                // The front door takes the middle of the ground floor.
                if side > 0.0 && y < base + 2.0 && i == n / 2 {
                    dark.cuboid(&t, Vec3::new(x, base + 1.0, z), Vec3::new(0.5, 1.0, 0.05), rgb(70, 48, 34));
                    // graphics: a lamp beside the door of an inn, a town
                    // house or the town hall, lit with the windows at dusk.
                    if matches!(b.kind, BuildingKind::Inn | BuildingKind::Townhouse | BuildingKind::TownHall) {
                        dark.cuboid(&t, Vec3::new(x + 0.85, base + 2.55, z + 0.1), Vec3::new(0.02, 0.06, 0.12), rgb(30, 28, 26));
                        lit.cuboid(&t, Vec3::new(x + 0.85, base + 2.3, z + 0.2), Vec3::new(0.08, 0.13, 0.08), rgb(255, 255, 255));
                    }
                    continue;
                }
                let on = (r >> (k % 60)) & 3 == 0;
                let m = if on { &mut *lit } else { &mut *dark };
                m.cuboid(&t, Vec3::new(x, y, z), Vec3::new(0.36, 0.52, 0.04), [1.0, 1.0, 1.0, 1.0]);
            }
            y += 2.9;
        }
    }
}

/// Lamplight in the windows from dusk to dawn.
pub fn light_windows(day: Res<crate::sky::Daylight>, lamp: Option<Res<Lamplight>>, mut mats: ResMut<Assets<StandardMaterial>>, mut last: Local<f32>) {
    let Some(lamp) = lamp else { return };
    if (day.dusk - *last).abs() < 0.01 {
        return;
    }
    *last = day.dusk;
    if let Some(mut m) = mats.get_mut(&lamp.0) {
        // Candle and lamp light: warm, bright enough to bloom a little.
        m.emissive = LinearRgba::rgb(1.0, 0.48, 0.14) * (day.dusk * 9_000.0);
    }
}

/// A walled block with a gable roof whose ridge runs along local X.
fn gabled(mb: &mut MeshBuilder, t: &Transform, hl: f32, hw: f32, base: f32, eave: f32, ridge: f32, wall: [f32; 4], roof: [f32; 4]) {
    let top = base + eave;
    mb.cuboid(t, Vec3::new(0.0, top / 2.0, 0.0), Vec3::new(hl, top / 2.0, hw), wall);
    let p = |x: f32, y: f32, z: f32| t.transform_point(Vec3::new(x, y, z));
    let (ox, oz) = (hl + 0.3, hw + 0.4);
    let r = base + ridge.max(eave + 0.5);
    mb.quad(p(-ox, top, oz), p(ox, top, oz), p(ox, r, 0.0), p(-ox, r, 0.0), roof);
    mb.quad(p(ox, top, -oz), p(-ox, top, -oz), p(-ox, r, 0.0), p(ox, r, 0.0), roof);
    // Gable ends.
    mb.tri(p(hl, top, hw), p(hl, top, -hw), p(hl, r - 0.2, 0.0), wall);
    mb.tri(p(-hl, top, -hw), p(-hl, top, hw), p(-hl, r - 0.2, 0.0), wall);
}

fn building(mb: &mut MeshBuilder, world: &World, origin: &Origin, b: &Building, id: u64) {
    let (t, base) = frame(world, origin, b);
    let r = mix64(world.params.seed ^ id.wrapping_mul(0x9E37_79B9));
    let (hl, hw) = (b.half_l_dm as f32 / 10.0, b.half_w_dm as f32 / 10.0);
    let (eave, ridge) = (b.eave_dm as f32 / 10.0, b.ridge_dm as f32 / 10.0);
    let plaster = [rgb(232, 224, 204), rgb(214, 200, 172), rgb(206, 192, 170), rgb(226, 214, 190)][(r % 4) as usize];
    // history: walls are built of the stone under them (brick on the clays).
    let (bx, by) = b.centre_m();
    let rock = world.rock_at_m(bx as i64, by as i64);
    let [sr, sg, sb] = rock.stone_rgb();
    let shade = [1.0, 0.92][((r >> 4) % 2) as usize];
    let stone = {
        let c = rgb(sr, sg, sb);
        [c[0] * shade, c[1] * shade, c[2] * shade, 1.0]
    };
    let tiles = [rgb(156, 64, 46), rgb(130, 60, 44), rgb(112, 70, 52)][((r >> 8) % 3) as usize];
    let slate = rgb(84, 86, 94);
    let thatch = rgb(150, 128, 82);
    let timber = rgb(118, 88, 60);
    let p = |x: f32, y: f32, z: f32| t.transform_point(Vec3::new(x, y, z));
    match b.kind {
        BuildingKind::House | BuildingKind::Inn => {
            let roof = if (r >> 12).is_multiple_of(4) { thatch } else { tiles };
            gabled(mb, &t, hl, hw, base, eave, ridge, plaster, roof);
            // A chimney.
            mb.cuboid(&t, Vec3::new(hl * 0.5, base + ridge * 0.95, hw * 0.3), Vec3::new(0.4, 1.0, 0.4), rgb(140, 110, 96));
            if b.kind == BuildingKind::Inn {
                mb.cuboid(&t, Vec3::new(0.0, base + eave * 0.7, hw + 0.9), Vec3::new(0.8, 0.5, 0.05), rgb(60, 40, 30));
            }
        }
        BuildingKind::Townhouse => {
            let roof = if (r >> 12).is_multiple_of(3) { slate } else { tiles };
            gabled(mb, &t, hl, hw, base, eave, ridge, plaster, roof);
            // String course and dormer for the taller town houses.
            mb.cuboid(&t, Vec3::new(0.0, base + eave * 0.5, 0.0), Vec3::new(hl + 0.05, 0.15, hw + 0.05), stone);
            mb.cuboid(&t, Vec3::new(0.0, base + eave + (ridge - eave) * 0.35, hw * 0.55), Vec3::new(0.7, 0.7, 0.6), roof);
        }
        BuildingKind::Church | BuildingKind::Cathedral => {
            gabled(mb, &t, hl, hw, base, eave, ridge, stone, slate);
            let towers: &[f32] = if b.kind == BuildingKind::Cathedral { &[-1.0, 1.0] } else { &[0.0] };
            let tw = if b.kind == BuildingKind::Cathedral { hw * 0.42 } else { hw * 0.6 };
            for &side in towers {
                let c = Vec3::new(-hl - tw * 0.6, 0.0, side * (hw - tw));
                let th = eave * 2.1;
                mb.cuboid(&t, c + Vec3::Y * (base + th / 2.0), Vec3::new(tw, th / 2.0, tw), stone);
                mb.cone(t.transform_point(c + Vec3::Y * (base + th)), tw * 1.25, eave * 1.4, 4, FRAC_PI_4, slate);
            }
            // An apse at the east end.
            mb.cone(p(hl, base, 0.0), hw * 0.9, eave * 0.95, 6, 0.0, stone);
        }
        BuildingKind::TownHall => {
            gabled(mb, &t, hl, hw, base, eave, ridge, rgb(220, 206, 176), slate);
            mb.cuboid(&t, Vec3::new(0.0, base + ridge + 1.5, 0.0), Vec3::new(1.4, 1.5, 1.4), rgb(220, 206, 176));
            mb.cone(p(0.0, base + ridge + 3.0, 0.0), 1.8, 3.5, 8, 0.0, rgb(70, 110, 96));
        }
        BuildingKind::Farmhouse => gabled(mb, &t, hl, hw, base, eave, ridge, plaster, if (r >> 12).is_multiple_of(2) { thatch } else { tiles }),
        BuildingKind::Barn => gabled(mb, &t, hl, hw, base, eave, ridge, timber, thatch),
        BuildingKind::Watermill => {
            gabled(mb, &t, hl, hw, base, eave, ridge, stone, tiles);
            // The wheel on the river side.
            let wheel = Transform::from_translation(p(0.0, base + 1.6, hw + 0.8)).with_rotation(t.rotation);
            for k in 0..6 {
                let w = wheel.with_rotation(t.rotation * Quat::from_rotation_z(k as f32 * TAU / 12.0));
                mb.cuboid(&w, Vec3::ZERO, Vec3::new(2.6, 0.18, 0.5), timber);
            }
        }
        BuildingKind::Windmill => {
            let rad = hl.max(hw);
            mb.cone(p(0.0, base, 0.0), rad, eave * 1.35, 8, 0.0, plaster);
            mb.cone(p(0.0, base + eave * 0.95, 0.0), rad * 0.85, ridge - eave + 1.5, 8, 0.0, thatch);
            // Four sails on the windward face.
            let hub = p(rad * 0.9, base + eave * 0.95, 0.0);
            let spin = (r % 90) as f32 / 90.0 * FRAC_PI_2;
            for k in 0..4 {
                let a = spin + k as f32 * FRAC_PI_2;
                let s = Transform::from_translation(hub).with_rotation(t.rotation * Quat::from_rotation_x(a));
                mb.cuboid(&s, Vec3::new(0.2, 0.0, 4.2), Vec3::new(0.05, 0.9, 4.0), rgb(236, 230, 214));
            }
        }
        BuildingKind::Barracks | BuildingKind::Warehouse => gabled(mb, &t, hl, hw, base, eave, ridge, stone, slate),
        BuildingKind::Ruin => {
            // Roofless walls, broken to different heights, grown green at the foot.
            let moss = [stone[0] * 0.75, stone[1] * 0.85, stone[2] * 0.7, 1.0];
            let t_w = 0.35;
            let hs = [eave, eave * 0.55, eave * 0.85, eave * 0.3];
            let k = (r % 4) as usize;
            let walls = [
                (Vec3::new(0.0, 0.0, hw - t_w), Vec3::new(hl, 0.0, t_w)),
                (Vec3::new(0.0, 0.0, -hw + t_w), Vec3::new(hl, 0.0, t_w)),
                (Vec3::new(hl - t_w, 0.0, 0.0), Vec3::new(t_w, 0.0, hw)),
                (Vec3::new(-hl + t_w, 0.0, 0.0), Vec3::new(t_w, 0.0, hw)),
            ];
            for (i, (c, h)) in walls.iter().enumerate() {
                let wh = hs[(i + k) % 4].max(0.6);
                // A gap in one wall: two stubs.
                if i == (k + 1) % 4 && hl > 3.0 {
                    let stub = Vec3::new(h.x * 0.3, wh / 2.0, h.z);
                    mb.cuboid(&t, *c + Vec3::new(-h.x * 0.65, base + wh / 2.0, 0.0), stub, stone);
                    mb.cuboid(&t, *c + Vec3::new(h.x * 0.65, base + wh * 0.3, 0.0), Vec3::new(stub.x, wh * 0.3, stub.z), stone);
                    continue;
                }
                mb.cuboid(&t, *c + Vec3::new(0.0, base + wh / 2.0, 0.0), Vec3::new(h.x, wh / 2.0, h.z), stone);
            }
            // Rubble and nettles inside.
            mb.cuboid(&t, Vec3::new(0.0, base + 0.25, 0.0), Vec3::new(hl * 0.8, 0.25, hw * 0.8), moss);
        }
        BuildingKind::Keep => {
            let ruined = ridge < eave;
            if hw < 1.5 {
                // A stretch of curtain wall with its merlons.
                mb.cuboid(&t, Vec3::new(0.0, base + eave / 2.0, 0.0), Vec3::new(hl, eave / 2.0, hw), stone);
                let n = (hl / 1.2) as i32;
                for i in 0..n {
                    let x = -hl + 0.6 + i as f32 * 2.4;
                    if x < hl {
                        mb.cuboid(&t, Vec3::new(x, base + eave + 0.45, 0.0), Vec3::new(0.5, 0.45, hw), stone);
                    }
                }
            } else {
                mb.cuboid(&t, Vec3::new(0.0, base + eave / 2.0, 0.0), Vec3::new(hl, eave / 2.0, hw), stone);
                // Corner turrets.
                for (sx, sz) in [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)] {
                    let top = if ruined && sx * sz > 0.0 { eave * 0.7 } else { eave + 2.0 };
                    mb.cuboid(&t, Vec3::new(sx * (hl - 0.8), base + top / 2.0, sz * (hw - 0.8)), Vec3::new(1.4, top / 2.0, 1.4), stone);
                }
                if ruined {
                    // A jagged top and a fallen corner.
                    mb.cuboid(&t, Vec3::new(hl * 0.3, base + eave + 1.2, hw * 0.5), Vec3::new(hl * 0.6, 1.2, hw * 0.4), stone);
                } else {
                    let n = (hl / 1.1) as i32;
                    for i in 0..n {
                        let x = -hl + 0.6 + i as f32 * 2.2;
                        for z in [-hw, hw] {
                            mb.cuboid(&t, Vec3::new(x, base + eave + 0.5, z * 0.96), Vec3::new(0.45, 0.5, 0.3), stone);
                        }
                    }
                    // A banner pole.
                    mb.cuboid(&t, Vec3::new(0.0, base + eave + 3.0, 0.0), Vec3::new(0.08, 3.0, 0.08), timber);
                    mb.cuboid(&t, Vec3::new(1.0, base + eave + 5.2, 0.0), Vec3::new(0.9, 0.5, 0.04), rgb(150, 36, 32));
                }
            }
        }
        BuildingKind::Cloister => gabled(mb, &t, hl, hw, base, eave, ridge, stone, tiles),
        BuildingKind::MineHead => {
            // A shed, a timber headframe over the shaft, and the spoil heap.
            gabled(mb, &t, hl * 0.6, hw, base, eave, ridge, timber, slate);
            let fx = hl * 0.75;
            for sz in [-1.0, 1.0] {
                let leg = Transform::from_translation(p(fx, base + 3.5, sz * 1.2)).with_rotation(t.rotation * Quat::from_rotation_x(sz * 0.18));
                mb.cuboid(&leg, Vec3::ZERO, Vec3::new(0.18, 3.6, 0.18), timber);
            }
            mb.cuboid(&t, Vec3::new(fx, base + 7.0, 0.0), Vec3::new(0.25, 0.25, 1.6), timber);
            mb.cone(p(-hl - 4.0, base - 0.2, hw + 2.0), 5.5, 3.2, 7, (r % 7) as f32, rgb(74, 66, 60));
        }
        BuildingKind::Lighthouse => {
            // A white tower tapering in stages, a lantern and a red cap.
            let rad = hl.max(hw);
            let stages = 5;
            for i in 0..stages {
                let f = i as f32 / stages as f32;
                let h0 = eave * f;
                let rr = rad * (1.0 - 0.35 * f);
                let band = if i % 2 == 0 { rgb(236, 232, 222) } else { rgb(170, 52, 44) };
                mb.cuboid(&t, Vec3::new(0.0, base + h0 + eave / stages as f32 / 2.0, 0.0), Vec3::new(rr, eave / stages as f32 / 2.0, rr), band);
            }
            mb.cuboid(&t, Vec3::new(0.0, base + eave + 1.2, 0.0), Vec3::new(rad * 0.5, 1.2, rad * 0.5), rgb(250, 226, 150));
            mb.cone(p(0.0, base + eave + 2.4, 0.0), rad * 0.7, ridge - eave, 8, 0.0, rgb(150, 40, 36));
        }
        BuildingKind::Magazine => {
            mb.cuboid(&t, Vec3::new(0.0, (base + eave) / 2.0, 0.0), Vec3::new(hl, (base + eave) / 2.0, hw), rgb(150, 140, 126));
            gabled(mb, &t, hl * 0.95, hw * 0.95, base + 0.1, eave, ridge, rgb(150, 140, 126), slate);
        }
    }
}

fn bridge(mb: &mut MeshBuilder, world: &World, origin: &Origin, br: &rl_world::Bridge) {
    let (dx, dy) = (br.dx as f32 / 1024.0, br.dy as f32 / 1024.0);
    let dir = Vec3::new(dx, 0.0, -dy).normalize_or(Vec3::X);
    let deck = br.deck_cm as f32 / 100.0;
    let (len, hw) = (br.len_m as f32 / 2.0 + 2.0, br.width_m as f32 / 2.0);
    let t = Transform::from_translation(to3(origin, br.x as f32, br.y as f32, deck)).with_rotation(Quat::from_rotation_arc(Vec3::X, dir));
    let (body, rail) = if br.stone { (rgb(176, 166, 150), rgb(190, 180, 164)) } else { (rgb(112, 84, 58), rgb(96, 72, 50)) };
    mb.cuboid(&t, Vec3::new(0.0, -0.4, 0.0), Vec3::new(len, 0.4, hw), body);
    mb.cuboid(&t, Vec3::new(0.0, -0.05, 0.0), Vec3::new(len, 0.06, hw * 0.8), rgb(150, 126, 92));
    for side in [-1.0, 1.0] {
        mb.cuboid(&t, Vec3::new(0.0, 0.55, side * (hw - 0.2)), Vec3::new(len, 0.55, 0.2), rail);
    }
    // Piers (or trestles) down into the water every 12 m or so.
    let n = ((len * 2.0) / 12.0).floor().max(1.0) as i32;
    for k in 1..n {
        let along = -len + k as f32 * len * 2.0 / n as f32;
        let w = t.transform_point(Vec3::new(along, 0.0, 0.0));
        let (wx, wy) = crate::from3(origin, w);
        let bed = world.height_f32(wx, wy).min(deck - 1.0);
        let h = (deck - bed) / 2.0 + 0.5;
        let pw = if br.stone { 1.6 } else { 0.35 };
        mb.cuboid(&t, Vec3::new(along, -h, 0.0), Vec3::new(pw, h, hw * if br.stone { 1.0 } else { 0.8 }), body);
    }
}

/// Outline of a fort in world metres: a star for the citadel, bastions on
/// the town wall, a square for a redoubt.
fn outline(f: &rl_world::Fort) -> Vec<(f32, f32)> {
    let (cx, cy, r) = (f.x as f32, f.y as f32, f.r_m as f32);
    let ring = |n: usize, out: f32, inn: f32, rot: f32| -> Vec<(f32, f32)> {
        (0..n * 2)
            .map(|k| {
                let a = rot + k as f32 * TAU / (n * 2) as f32;
                let rr = if k % 2 == 0 { r * out } else { r * inn };
                (cx + a.cos() * rr, cy + a.sin() * rr)
            })
            .collect()
    };
    match f.kind {
        FortKind::Citadel => ring(5, 1.18, 0.86, 0.3),
        FortKind::TownWall => ring(10, 1.06, 0.97, 0.1),
        FortKind::Redoubt => (0..4).map(|k| {
            let a = FRAC_PI_4 + k as f32 * FRAC_PI_2;
            (cx + a.cos() * r * 1.3, cy + a.sin() * r * 1.3)
        })
        .collect(),
    }
}

fn fort(mb: &mut MeshBuilder, world: &World, origin: &Origin, f: &rl_world::Fort) {
    let pts = outline(f);
    let (cx, cy) = (f.x as f32, f.y as f32);
    let (height, glacis, wall) = match f.kind {
        FortKind::Citadel => (6.0, 12.0, rgb(168, 156, 132)),
        FortKind::TownWall => (7.0, 6.0, rgb(176, 164, 140)),
        FortKind::Redoubt => (2.6, 7.0, rgb(118, 104, 78)),
    };
    let turf = rgb(96, 118, 64);
    for k in 0..pts.len() {
        let (a, b) = (pts[k], pts[(k + 1) % pts.len()]);
        let mid = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
        // Gates: the town wall opens where a road passes.
        if f.kind == FortKind::TownWall && (0..5).any(|s| {
            let t = s as f32 / 4.0;
            world.road_class[world_idx(world, a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)] >= 2
        }) {
            let g = world.height_f32(mid.0, mid.1);
            for e in [a, b] {
                let tr = Transform::from_translation(to3(origin, e.0, e.1, g));
                mb.cuboid(&tr, Vec3::new(0.0, height * 0.75, 0.0), Vec3::new(3.0, height * 0.75, 3.0), wall);
            }
            continue;
        }
        let out = |p: (f32, f32), d: f32| {
            let (vx, vy) = (p.0 - cx, p.1 - cy);
            let l = (vx * vx + vy * vy).sqrt().max(1.0);
            (p.0 + vx / l * d, p.1 + vy / l * d)
        };
        let g = |p: (f32, f32)| world.height_f32(p.0, p.1);
        let (ao, bo) = (out(a, glacis), out(b, glacis));
        let (ai, bi) = (out(a, -3.0), out(b, -3.0));
        let ha = g(a).max(0.5) + height;
        let hb = g(b).max(0.5) + height;
        let v = |p: (f32, f32), h: f32| to3(origin, p.0, p.1, h);
        // Glacis: earth sloping up to the foot of the wall.
        mb.quad(v(ao, g(ao) - 0.3), v(bo, g(bo) - 0.3), v(b, ha - height * 0.55), v(a, ha - height * 0.55), turf);
        mb.quad(v(a, ha - height * 0.55), v(b, hb - height * 0.55), v(b, hb), v(a, ha), wall);
        // Rampart walk and the inner slope.
        mb.quad(v(a, ha), v(b, hb), v(bi, hb - 0.2), v(ai, ha - 0.2), turf);
        mb.quad(v(ai, ha - 0.2), v(bi, hb - 0.2), v(out(b, -9.0), g(out(b, -9.0))), v(out(a, -9.0), g(out(a, -9.0))), turf);
        // A parapet.
        mb.quad(v(a, ha), v(b, hb), v(b, hb + 1.1), v(a, ha + 1.1), wall);
    }
}

fn world_idx(world: &World, x: f32, y: f32) -> usize {
    let sp = world.params.spacing_m as f32;
    let i = ((x + sp / 2.0) / sp).clamp(0.0, (world.n - 1) as f32) as usize;
    let j = ((y + sp / 2.0) / sp).clamp(0.0, (world.n - 1) as f32) as usize;
    world.idx(i, j)
}

fn herd(mb: &mut MeshBuilder, world: &World, origin: &Origin, h: &rl_world::Herd, id: u64) {
    let spread = match h.kind {
        HerdKind::Sheep => 22.0,
        HerdKind::Deer => 18.0,
        _ => 26.0,
    };
    for k in 0..h.count as u64 {
        let r = mix64(world.params.seed ^ 0x4E4D ^ (id << 8) ^ k);
        let a = (r & 0xffff) as f32 / 65_535.0 * TAU;
        let d = ((r >> 16) & 0xffff) as f32 / 65_535.0;
        let (x, y) = (h.x as f32 + a.cos() * d.sqrt() * spread, h.y as f32 + a.sin() * d.sqrt() * spread);
        let g = world.height_f32(x, y);
        let rot = ((r >> 32) & 0xff) as f32 / 40.0;
        let t = Transform::from_translation(to3(origin, x, y, g)).with_rotation(Quat::from_rotation_y(rot));
        let tone = 0.85 + ((r >> 40) & 0xff) as f32 / 255.0 * 0.3;
        let tint = |c: [f32; 4]| [c[0] * tone, c[1] * tone, c[2] * tone, 1.0];
        let legs = |mb: &mut MeshBuilder, hl: f32, hw: f32, leg: f32, c: [f32; 4]| {
            for (sx, sz) in [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)] {
                mb.cuboid(&t, Vec3::new(sx * hl * 0.75, leg / 2.0, sz * hw * 0.6), Vec3::new(0.08, leg / 2.0, 0.08), c);
            }
        };
        match h.kind {
            HerdKind::Cattle => {
                let c = tint([rgb(120, 78, 50), rgb(60, 50, 44), rgb(220, 214, 204), rgb(150, 100, 60)][((r >> 48) % 4) as usize]);
                legs(mb, 0.9, 0.35, 0.7, c);
                mb.cuboid(&t, Vec3::new(0.0, 1.05, 0.0), Vec3::new(1.0, 0.4, 0.38), c);
                mb.cuboid(&t, Vec3::new(1.15, 1.2, 0.0), Vec3::new(0.3, 0.22, 0.2), c);
            }
            HerdKind::Horses => {
                let c = tint([rgb(110, 70, 40), rgb(60, 40, 30), rgb(170, 150, 130)][((r >> 48) % 3) as usize]);
                legs(mb, 0.8, 0.3, 0.95, c);
                mb.cuboid(&t, Vec3::new(0.0, 1.3, 0.0), Vec3::new(0.85, 0.32, 0.28), c);
                mb.cuboid(&t, Vec3::new(0.95, 1.75, 0.0), Vec3::new(0.18, 0.4, 0.13), c);
                mb.cuboid(&t, Vec3::new(1.2, 2.05, 0.0), Vec3::new(0.28, 0.14, 0.12), c);
            }
            HerdKind::Sheep => {
                let c = tint(rgb(226, 222, 206));
                mb.blob(t.transform_point(Vec3::new(0.0, 0.55, 0.0)), Vec3::new(0.6, 0.38, 0.38), rot, c);
                mb.cuboid(&t, Vec3::new(0.6, 0.6, 0.0), Vec3::new(0.15, 0.13, 0.11), rgb(50, 46, 42));
            }
            HerdKind::Deer => {
                let c = tint(rgb(150, 104, 62));
                legs(mb, 0.55, 0.22, 0.8, c);
                mb.cuboid(&t, Vec3::new(0.0, 1.0, 0.0), Vec3::new(0.6, 0.25, 0.2), c);
                mb.cuboid(&t, Vec3::new(0.7, 1.35, 0.0), Vec3::new(0.12, 0.3, 0.1), c);
            }
        }
    }
}

/// A pier from the shore to the pier head, with boats moored along it.
fn harbour(mb: &mut MeshBuilder, world: &World, origin: &Origin, h: &rl_world::Harbour, id: u64) {
    use rl_world::HarbourKind;
    let (sx, sy, ex, ey) = (h.sx as f32, h.sy as f32, h.x as f32, h.y as f32);
    let len = ((ex - sx).powi(2) + (ey - sy).powi(2)).sqrt().max(6.0);
    let dir = Vec3::new(ex - sx, 0.0, -(ey - sy)).normalize_or(Vec3::X);
    let (mx, my) = ((sx + ex) / 2.0, (sy + ey) / 2.0);
    let stone = h.kind == HarbourKind::Port;
    let deck = world.height_f32(sx, sy).max(0.0) + if stone { 1.6 } else { 1.1 };
    let t = Transform::from_translation(to3(origin, mx, my, deck)).with_rotation(Quat::from_rotation_arc(Vec3::X, dir));
    let hw = match h.kind {
        HarbourKind::Port => 5.0,
        HarbourKind::Quay => 3.0,
        HarbourKind::Cove => 1.2,
    };
    let half = len / 2.0 + 4.0;
    if stone {
        // A stone mole down to the sea bed.
        let depth = h.depth_cm as f32 / 100.0 + deck + 1.0;
        mb.cuboid(&t, Vec3::new(0.0, -depth / 2.0, 0.0), Vec3::new(half, depth / 2.0, hw), rgb(150, 142, 128));
        mb.cuboid(&t, Vec3::new(0.0, 0.05, 0.0), Vec3::new(half, 0.06, hw * 0.9), rgb(168, 160, 142));
    } else {
        mb.cuboid(&t, Vec3::new(0.0, 0.0, 0.0), Vec3::new(half, 0.15, hw), rgb(112, 84, 58));
        let n = (len / 5.0) as i32;
        for k in 0..=n {
            let x = -half + k as f32 * 5.0;
            for z in [-hw, hw] {
                mb.cuboid(&t, Vec3::new(x, -2.5, z), Vec3::new(0.18, 2.6, 0.18), rgb(84, 64, 46));
            }
        }
    }
    // Boats alongside: hulls with a mast, a few sizes.
    let r = mix64(world.params.seed ^ id.wrapping_mul(0xB0A7));
    for b in 0..h.berths.min(6) as u32 {
        let side = if b % 2 == 0 { 1.0 } else { -1.0 };
        let along = half - 6.0 - (b / 2) as f32 * 11.0;
        if along < -half {
            break;
        }
        let big = stone && b < 2;
        let (bl, bw, mast) = if big { (9.0, 2.4, 11.0) } else { (3.6 + ((r >> (b * 3)) % 3) as f32, 1.1, 4.5) };
        let c = Vec3::new(along, -deck + 0.35 + world.height_f32(mx, my).min(0.0) * 0.0, side * (hw + bw + 0.4));
        let hull = [rgb(70, 52, 38), rgb(40, 52, 70), rgb(110, 40, 34), rgb(60, 70, 54)][((r >> (b * 5)) % 4) as usize];
        mb.cuboid(&t, c, Vec3::new(bl / 2.0, 0.45, bw / 2.0), hull);
        mb.cuboid(&t, c + Vec3::new(bl / 2.0 + 0.6, 0.15, 0.0), Vec3::new(0.7, 0.3, bw / 3.0), hull);
        mb.cuboid(&t, c + Vec3::new(0.0, 0.5, 0.0), Vec3::new(bl / 2.0 - 0.3, 0.06, bw / 2.0 - 0.15), rgb(150, 120, 84));
        mb.cuboid(&t, c + Vec3::new(0.0, mast / 2.0 + 0.5, 0.0), Vec3::new(0.09, mast / 2.0, 0.09), rgb(90, 70, 50));
        if big {
            mb.cuboid(&t, c + Vec3::new(1.0, mast * 0.8, 0.0), Vec3::new(0.06, 0.06, 2.6), rgb(90, 70, 50));
        }
    }
}

/// The marks on the ground of the named landmarks.
fn feature_mark(mb: &mut MeshBuilder, world: &World, origin: &Origin, f: &rl_world::Feature, id: u64) {
    use rl_world::FeatureKind;
    let (x, y) = (f.x as f32, f.y as f32);
    let ground = |x: f32, y: f32| world.height_f32(x, y);
    let r = mix64(world.params.seed ^ id.wrapping_mul(0x57_0E5));
    let grey = rgb(150, 148, 140);
    match f.kind {
        FeatureKind::Stones => {
            // A ring of uprights, one fallen, and a tall king stone outside.
            let n = 9 + (r % 5) as i32;
            for k in 0..n {
                let a = k as f32 / n as f32 * TAU;
                let (px, py) = (x + a.cos() * 9.0, y + a.sin() * 9.0);
                let h = 1.4 + ((r >> k) % 4) as f32 * 0.4;
                let t = Transform::from_translation(to3(origin, px, py, ground(px, py))).with_rotation(Quat::from_rotation_y(-a));
                if k == 2 {
                    mb.cuboid(&t, Vec3::new(0.0, 0.3, 0.0), Vec3::new(h / 2.0, 0.3, 0.4), grey);
                } else {
                    mb.cuboid(&t, Vec3::new(0.0, h / 2.0, 0.0), Vec3::new(0.35, h / 2.0, 0.55), grey);
                }
            }
            let (kx, ky) = (x + 15.0, y + 4.0);
            let t = Transform::from_translation(to3(origin, kx, ky, ground(kx, ky)));
            mb.cuboid(&t, Vec3::new(0.0, 1.6, 0.0), Vec3::new(0.5, 1.6, 0.7), grey);
        }
        FeatureKind::Well => {
            let t = Transform::from_translation(to3(origin, x, y, ground(x, y)));
            mb.cone(t.translation, 1.3, 0.8, 8, 0.0, grey);
            mb.cuboid(&t, Vec3::new(0.0, 1.4, 0.0), Vec3::new(0.08, 0.8, 1.2), rgb(96, 74, 52));
        }
        FeatureKind::Battlefield => {
            // A memorial obelisk on the field.
            let t = Transform::from_translation(to3(origin, x, y, ground(x, y)));
            mb.cuboid(&t, Vec3::new(0.0, 0.4, 0.0), Vec3::new(1.2, 0.4, 1.2), grey);
            mb.cuboid(&t, Vec3::new(0.0, 2.6, 0.0), Vec3::new(0.45, 1.8, 0.45), rgb(196, 190, 176));
            mb.cone(t.translation + Vec3::Y * 4.4, 0.6, 0.8, 4, FRAC_PI_4, rgb(196, 190, 176));
        }
        FeatureKind::Peak => {
            // A summit cairn.
            let t = Transform::from_translation(to3(origin, x, y, ground(x, y)));
            mb.cone(t.translation, 1.6, 2.0, 6, 0.0, grey);
        }
        _ => {}
    }
}
