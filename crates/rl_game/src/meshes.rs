//! Tiny flat-shaded mesh builder for the low-poly miniatures: figures, trees,
//! houses, colours. Everything is vertex-coloured so a whole chunk of trees or
//! a whole village is one draw.

use rl_sim::custom::Headgear;
use bevy::{asset::RenderAssetUsages, mesh::Indices, prelude::*, render::render_resource::PrimitiveTopology};

#[derive(Default)]
pub struct MeshBuilder {
    pub pos: Vec<[f32; 3]>,
    pub nrm: Vec<[f32; 3]>,
    pub col: Vec<[f32; 4]>,
    pub idx: Vec<u32>,
}

impl MeshBuilder {
    /// One flat-shaded triangle (counter-clockwise seen from outside).
    pub fn tri(&mut self, a: Vec3, b: Vec3, c: Vec3, color: [f32; 4]) {
        let n = (b - a).cross(c - a).normalize_or_zero();
        let base = self.pos.len() as u32;
        for p in [a, b, c] {
            self.pos.push(p.to_array());
            self.nrm.push(n.to_array());
            self.col.push(color);
        }
        self.idx.extend_from_slice(&[base, base + 1, base + 2]);
    }

    pub fn quad(&mut self, a: Vec3, b: Vec3, c: Vec3, d: Vec3, color: [f32; 4]) {
        self.tri(a, b, c, color);
        self.tri(a, c, d, color);
    }

    /// Axis-aligned box in the frame `t` (centre `c`, half extents `h`).
    pub fn cuboid(&mut self, t: &Transform, c: Vec3, h: Vec3, color: [f32; 4]) {
        let p = |x: f32, y: f32, z: f32| t.transform_point(c + Vec3::new(x * h.x, y * h.y, z * h.z));
        let v = [
            p(-1., -1., -1.),
            p(1., -1., -1.),
            p(1., 1., -1.),
            p(-1., 1., -1.),
            p(-1., -1., 1.),
            p(1., -1., 1.),
            p(1., 1., 1.),
            p(-1., 1., 1.),
        ];
        self.quad(v[4], v[5], v[6], v[7], color); // +z
        self.quad(v[1], v[0], v[3], v[2], color); // -z
        self.quad(v[5], v[1], v[2], v[6], color); // +x
        self.quad(v[0], v[4], v[7], v[3], color); // -x
        self.quad(v[3], v[7], v[6], v[2], color); // +y
        self.quad(v[0], v[1], v[5], v[4], color); // -y
    }

    /// Cone with `sides` facets, base centred at `base`.
    pub fn cone(&mut self, base: Vec3, radius: f32, height: f32, sides: u32, rot: f32, color: [f32; 4]) {
        let apex = base + Vec3::Y * height;
        for s in 0..sides {
            let a0 = rot + s as f32 / sides as f32 * std::f32::consts::TAU;
            let a1 = rot + (s + 1) as f32 / sides as f32 * std::f32::consts::TAU;
            let p0 = base + Vec3::new(a0.cos() * radius, 0.0, a0.sin() * radius);
            let p1 = base + Vec3::new(a1.cos() * radius, 0.0, a1.sin() * radius);
            self.tri(p0, apex, p1, color);
        }
    }

    /// Faceted blob (stretched octahedron, split once) for deciduous canopies.
    pub fn blob(&mut self, c: Vec3, r: Vec3, rot: f32, color: [f32; 4]) {
        let q = Quat::from_rotation_y(rot);
        let ring: Vec<Vec3> = (0..6)
            .map(|k| {
                let a = k as f32 / 6.0 * std::f32::consts::TAU;
                c + q * Vec3::new(a.cos() * r.x, 0.0, a.sin() * r.z)
            })
            .collect();
        let top = c + Vec3::Y * r.y;
        let bot = c - Vec3::Y * r.y * 0.6;
        let shade = |k: f32| [color[0] * k, color[1] * k, color[2] * k, 1.0];
        for k in 0..6 {
            let (a, b) = (ring[k], ring[(k + 1) % 6]);
            self.tri(a, top, b, shade(1.0 + 0.06 * (k % 2) as f32));
            self.tri(b, bot, a, shade(0.8));
        }
    }

    pub fn build(self) -> Mesh {
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD)
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.pos)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.nrm)
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.col)
            .with_inserted_indices(Indices::U32(self.idx))
    }
}

pub fn rgb(r: u8, g: u8, b: u8) -> [f32; 4] {
    let c = Color::srgb_u8(r, g, b).to_linear();
    [c.red, c.green, c.blue, 1.0]
}

#[derive(Clone)]
pub struct Uniform {
    pub coat: [f32; 4],
    pub facings: [f32; 4],
    pub trousers: [f32; 4],
    pub hat: [f32; 4],
    pub headgear: rl_sim::custom::Headgear,
}

impl Uniform {
    pub fn french_line() -> Uniform {
        Uniform { coat: rgb(32, 52, 128), facings: rgb(235, 232, 220), trousers: rgb(232, 228, 214), hat: rgb(22, 22, 26), headgear: Headgear::Shako }
    }
    pub fn british_line() -> Uniform {
        Uniform { coat: rgb(176, 30, 34), facings: rgb(236, 232, 214), trousers: rgb(96, 98, 104), hat: rgb(22, 22, 26), headgear: Headgear::Shako }
    }
    /// The sim's uniform for a battalion (M7), as paint.
    pub fn from_sim(u: &rl_sim::custom::Uniform) -> Uniform {
        let c = |r: rl_sim::custom::Rgb| rgb(r.0, r.1, r.2);
        let hat = match u.headgear {
            Headgear::Helmet => rgb(176, 150, 86),
            Headgear::Bearskin => rgb(28, 22, 18),
            Headgear::Cap => c(u.coat),
            _ => rgb(22, 22, 26),
        };
        Uniform { coat: c(u.coat), facings: c(u.facings), trousers: c(u.trousers), hat, headgear: u.headgear }
    }
}

/// The hat on a figure whose head is centred at `head` (half size 0.1).
fn headgear(m: &mut MeshBuilder, head: Vec3, u: &Uniform, plume: [f32; 4]) {
    let t = Transform::IDENTITY;
    match u.headgear {
        Headgear::Shako => {
            m.cuboid(&t, head + Vec3::new(0.0, 0.22, 0.0), Vec3::new(0.11, 0.12, 0.11), u.hat);
            m.cuboid(&t, head + Vec3::new(0.0, 0.12, -0.12), Vec3::new(0.11, 0.015, 0.04), u.hat);
            m.cuboid(&t, head + Vec3::new(0.0, 0.37, -0.06), Vec3::new(0.025, 0.04, 0.025), plume);
        }
        Headgear::Bearskin => {
            // Tall fur cap, wider at the top, with a plume at the side.
            m.cuboid(&t, head + Vec3::new(0.0, 0.25, 0.0), Vec3::new(0.12, 0.17, 0.12), u.hat);
            m.cuboid(&t, head + Vec3::new(0.0, 0.42, 0.0), Vec3::new(0.135, 0.06, 0.13), u.hat);
            m.cuboid(&t, head + Vec3::new(-0.13, 0.4, 0.0), Vec3::new(0.02, 0.08, 0.02), u.facings);
        }
        Headgear::Bicorne => {
            // Worn athwart: a wide flat crescent across the head.
            m.cuboid(&t, head + Vec3::new(0.0, 0.15, 0.0), Vec3::new(0.2, 0.06, 0.06), u.hat);
            m.cuboid(&t, head + Vec3::new(0.0, 0.21, 0.0), Vec3::new(0.12, 0.04, 0.05), u.hat);
            m.cuboid(&t, head + Vec3::new(0.0, 0.2, -0.065), Vec3::new(0.035, 0.035, 0.01), plume);
        }
        Headgear::Helmet => {
            m.cuboid(&t, head + Vec3::new(0.0, 0.17, 0.0), Vec3::new(0.115, 0.09, 0.12), u.hat);
            m.cuboid(&t, head + Vec3::new(0.0, 0.29, 0.02), Vec3::new(0.025, 0.05, 0.14), rgb(30, 26, 22));
        }
        Headgear::Cap => {
            m.cuboid(&t, head + Vec3::new(0.0, 0.14, 0.0), Vec3::new(0.105, 0.05, 0.105), u.hat);
            m.cuboid(&t, head + Vec3::new(0.0, 0.1, -0.11), Vec3::new(0.09, 0.01, 0.04), rgb(30, 26, 22));
        }
    }
}

/// A 28 mm-style line infantryman, 1.75 m tall, musket at the shoulder.
/// Local frame: +Y up, -Z forward (Bevy's forward).
pub fn soldier(u: &Uniform) -> Mesh {
    let mut m = MeshBuilder::default();
    let t = Transform::IDENTITY;
    let skin = rgb(222, 178, 150);
    let black = rgb(20, 18, 16);
    let wood = rgb(110, 70, 38);
    let steel = rgb(170, 170, 176);
    let white = rgb(240, 238, 228);
    // Gaiters and legs.
    m.cuboid(&t, Vec3::new(-0.09, 0.22, 0.0), Vec3::new(0.07, 0.22, 0.08), black);
    m.cuboid(&t, Vec3::new(0.09, 0.22, 0.0), Vec3::new(0.07, 0.22, 0.08), black);
    m.cuboid(&t, Vec3::new(-0.09, 0.6, 0.0), Vec3::new(0.075, 0.17, 0.085), u.trousers);
    m.cuboid(&t, Vec3::new(0.09, 0.6, 0.0), Vec3::new(0.075, 0.17, 0.085), u.trousers);
    // Coat with turnbacks, crossbelts, pack.
    m.cuboid(&t, Vec3::new(0.0, 1.06, 0.0), Vec3::new(0.2, 0.3, 0.12), u.coat);
    m.cuboid(&t, Vec3::new(0.0, 0.8, 0.08), Vec3::new(0.18, 0.08, 0.05), u.facings);
    m.cuboid(&t, Vec3::new(0.0, 1.08, -0.125), Vec3::new(0.035, 0.27, 0.01), white);
    m.cuboid(&t, Vec3::new(0.0, 1.06, 0.2), Vec3::new(0.16, 0.17, 0.08), rgb(80, 62, 44));
    // Arms, the musket and the rammer are "parked": built in their own frames
    // far above the figure, and placed by the figure shader each frame, so
    // the drill (prime, load, ram, present, fire) can move them. Without the
    // figure shader nothing would be drawn in the right place; every material
    // that draws a soldier is a `FigureMaterial`.
    let park = |part: f32| Transform::from_xyz(0.0, PARK_STEP * part, 0.0);
    // Arms hang from the shoulder pivot (0.25 m out, 1.3 m up).
    m.cuboid(&park(PART_LEFT_ARM), Vec3::new(0.0, -0.25, 0.0), Vec3::new(0.055, 0.25, 0.06), u.coat);
    m.cuboid(&park(PART_RIGHT_ARM), Vec3::new(0.0, -0.25, 0.0), Vec3::new(0.055, 0.25, 0.06), u.coat);
    m.cuboid(&park(PART_LEFT_ARM), Vec3::new(0.0, -0.53, 0.0), Vec3::new(0.04, 0.035, 0.045), skin);
    m.cuboid(&park(PART_RIGHT_ARM), Vec3::new(0.0, -0.53, 0.0), Vec3::new(0.04, 0.035, 0.045), skin);
    // Head and headgear.
    m.cuboid(&t, Vec3::new(0.0, 1.48, 0.0), Vec3::new(0.1, 0.11, 0.1), skin);
    headgear(&mut m, Vec3::new(0.0, 1.48, 0.0), u, white);
    // Musket with bayonet, along its own y axis; the lock (black) at the grip.
    m.cuboid(&park(PART_MUSKET), Vec3::ZERO, Vec3::new(0.025, 0.72, 0.03), wood);
    m.cuboid(&park(PART_MUSKET), Vec3::new(0.0, 0.3, 0.0), Vec3::new(0.012, 0.42, 0.012), steel);
    m.cuboid(&park(PART_MUSKET), Vec3::new(0.0, -0.1, -0.035), Vec3::new(0.02, 0.05, 0.012), black);
    m.cuboid(&park(PART_MUSKET), Vec3::new(0.0, 0.95, 0.0), Vec3::new(0.008, 0.23, 0.008), steel);
    // The rammer, drawn only while ramming.
    m.cuboid(&park(PART_RAMMER), Vec3::ZERO, Vec3::new(0.006, 0.25, 0.006), steel);
    m.build()
}

/// Height between parked parts (see `soldier`): far above any figure.
pub const PARK_STEP: f32 = 10.0;
pub const PART_MUSKET: f32 = 2.0;
pub const PART_LEFT_ARM: f32 = 3.0;
pub const PART_RIGHT_ARM: f32 = 4.0;
pub const PART_RAMMER: f32 = 5.0;

/// Colour party: a pole with a regimental flag, carried by the centre company.
pub fn colours(french: bool) -> Mesh {
    let mut m = MeshBuilder::default();
    let t = Transform::IDENTITY;
    m.cuboid(&t, Vec3::new(0.0, 1.6, 0.0), Vec3::new(0.025, 1.6, 0.025), rgb(90, 60, 30));
    m.cone(Vec3::new(0.0, 3.2, 0.0), 0.06, 0.25, 4, 0.0, rgb(212, 176, 60));
    let flag = |m: &mut MeshBuilder, x0: f32, x1: f32, y0: f32, y1: f32, col: [f32; 4], z: f32| {
        let w = |x: f32| (x * 2.2).sin() * 0.08 + z;
        let p = |x: f32, y: f32| Vec3::new(x, y, w(x));
        m.quad(p(x0, y0), p(x1, y0), p(x1, y1), p(x0, y1), col);
        let q = |x: f32, y: f32| Vec3::new(x, y, w(x) - 2.0 * z);
        m.quad(q(x1, y0), q(x0, y0), q(x0, y1), q(x1, y1), col);
    };
    if french {
        // Vertical tricolour.
        for (k, col) in [rgb(30, 50, 150), rgb(240, 238, 230), rgb(190, 30, 36)].into_iter().enumerate() {
            let x0 = 0.03 + k as f32 * 0.4;
            flag(&mut m, x0, x0 + 0.4, 2.1, 3.1, col, 0.0);
        }
    } else {
        // Buff field with a red cross: a regimental colour, not a national flag.
        flag(&mut m, 0.03, 1.23, 2.1, 3.1, rgb(214, 190, 120), 0.0);
        flag(&mut m, 0.03, 1.23, 2.52, 2.68, rgb(176, 30, 36), 0.01);
        flag(&mut m, 0.55, 0.71, 2.1, 3.1, rgb(176, 30, 36), 0.01);
    }
    m.build()
}

/// A horse and rider, 2.4 m tall at the helmet. Local frame as `soldier`.
pub fn horseman(u: &Uniform, horse: [f32; 4]) -> Mesh {
    let mut m = MeshBuilder::default();
    let t = Transform::IDENTITY;
    let black = rgb(20, 18, 16);
    let steel = rgb(178, 178, 186);
    let skin = rgb(222, 178, 150);
    // Legs, body, neck, head of the horse.
    for (x, z) in [(-0.18, -0.65), (0.18, -0.65), (-0.18, 0.6), (0.18, 0.6)] {
        m.cuboid(&t, Vec3::new(x, 0.42, z), Vec3::new(0.06, 0.42, 0.07), horse);
        m.cuboid(&t, Vec3::new(x, 0.05, z), Vec3::new(0.065, 0.05, 0.075), black);
    }
    m.cuboid(&t, Vec3::new(0.0, 1.1, 0.0), Vec3::new(0.26, 0.28, 0.85), horse);
    let neck = Transform::from_xyz(0.0, 1.45, -0.8).with_rotation(Quat::from_rotation_x(0.7));
    m.cuboid(&neck, Vec3::ZERO, Vec3::new(0.13, 0.36, 0.17), horse);
    m.cuboid(&t, Vec3::new(0.0, 1.72, -1.12), Vec3::new(0.11, 0.12, 0.28), horse);
    m.cuboid(&t, Vec3::new(0.0, 1.1, 0.92), Vec3::new(0.05, 0.3, 0.06), black); // tail
    // Saddle cloth, rider, sword, helmet with plume.
    m.cuboid(&t, Vec3::new(0.0, 1.4, 0.1), Vec3::new(0.3, 0.03, 0.35), u.facings);
    m.cuboid(&t, Vec3::new(-0.2, 1.2, 0.0), Vec3::new(0.06, 0.25, 0.09), u.trousers);
    m.cuboid(&t, Vec3::new(0.2, 1.2, 0.0), Vec3::new(0.06, 0.25, 0.09), u.trousers);
    m.cuboid(&t, Vec3::new(0.0, 1.75, 0.05), Vec3::new(0.19, 0.3, 0.12), u.coat);
    m.cuboid(&t, Vec3::new(0.0, 2.15, 0.05), Vec3::new(0.1, 0.1, 0.1), skin);
    headgear(&mut m, Vec3::new(0.0, 2.15, 0.05), u, steel);
    let sword = Transform::from_xyz(0.27, 2.0, -0.15).with_rotation(Quat::from_rotation_x(-0.5));
    m.cuboid(&sword, Vec3::ZERO, Vec3::new(0.015, 0.45, 0.02), steel);
    m.build()
}

/// A 6-pounder field gun on its carriage, muzzle toward -Z.
pub fn gun(french: bool) -> Mesh {
    let mut m = MeshBuilder::default();
    let t = Transform::IDENTITY;
    let wood = if french { rgb(96, 112, 64) } else { rgb(70, 84, 108) };
    let bronze = rgb(150, 112, 52);
    let iron = rgb(40, 40, 44);
    // Trail, axle, wheels (as faceted discs), barrel.
    let trail = Transform::from_xyz(0.0, 0.45, 1.0).with_rotation(Quat::from_rotation_x(0.28));
    m.cuboid(&trail, Vec3::ZERO, Vec3::new(0.14, 0.08, 1.05), wood);
    m.cuboid(&t, Vec3::new(0.0, 0.7, 0.0), Vec3::new(0.75, 0.05, 0.05), iron);
    for x in [-0.72f32, 0.72] {
        let n = 10;
        for k in 0..n {
            let a0 = k as f32 / n as f32 * std::f32::consts::TAU;
            let a1 = (k + 1) as f32 / n as f32 * std::f32::consts::TAU;
            let p = |a: f32, r: f32| Vec3::new(x, 0.7 + a.sin() * r, a.cos() * r);
            m.quad(p(a0, 0.7), p(a1, 0.7), p(a1, 0.6), p(a0, 0.6), wood);
            m.quad(p(a1, 0.7), p(a0, 0.7), p(a0, 0.6), p(a1, 0.6), wood);
        }
        m.cuboid(&t, Vec3::new(x, 0.7, 0.0), Vec3::new(0.06, 0.1, 0.1), iron);
    }
    let barrel = Transform::from_xyz(0.0, 0.95, -0.35);
    m.cuboid(&barrel, Vec3::ZERO, Vec3::new(0.11, 0.11, 0.95), bronze);
    m.cuboid(&barrel, Vec3::new(0.0, 0.0, 0.85), Vec3::new(0.14, 0.14, 0.12), bronze);
    m.build()
}

/// A puff of powder smoke: a soft faceted blob, tinted white.
pub fn smoke_puff() -> Mesh {
    let mut m = MeshBuilder::default();
    m.blob(Vec3::new(0.0, 0.6, 0.0), Vec3::new(1.0, 0.75, 1.0), 0.0, [1.0, 1.0, 1.0, 1.0]);
    m.blob(Vec3::new(0.55, 0.85, 0.3), Vec3::new(0.7, 0.55, 0.7), 0.7, [1.0, 1.0, 1.0, 1.0]);
    m.blob(Vec3::new(-0.5, 0.8, -0.25), Vec3::new(0.65, 0.5, 0.65), 1.3, [1.0, 1.0, 1.0, 1.0]);
    m.build()
}

pub fn french_hussar() -> Uniform {
    Uniform { coat: rgb(40, 110, 60), facings: rgb(200, 40, 40), trousers: rgb(200, 40, 40), hat: rgb(178, 178, 186), headgear: Headgear::Helmet }
}

pub fn allied_dragoon() -> Uniform {
    Uniform { coat: rgb(170, 28, 32), facings: rgb(30, 40, 90), trousers: rgb(220, 216, 200), hat: rgb(178, 178, 186), headgear: Headgear::Helmet }
}

// ---------------------------------------------------------------------------
// graphics: the regiment's command figures. Officers, drummers, sappers and
// the colour-bearer stand in their regulation places around the men (see
// `command.rs`). Same frame and scale as `soldier`.

/// A faceted cylinder along +Y, base centred at `base`.
fn cylinder(m: &mut MeshBuilder, t: &Transform, base: Vec3, radius: f32, height: f32, sides: u32, side_col: [f32; 4], cap_col: [f32; 4]) {
    let ring = |a: f32, y: f32| t.transform_point(base + Vec3::new(a.cos() * radius, y, a.sin() * radius));
    let top = t.transform_point(base + Vec3::Y * height);
    let bot = t.transform_point(base);
    for s in 0..sides {
        let a0 = s as f32 / sides as f32 * std::f32::consts::TAU;
        let a1 = (s + 1) as f32 / sides as f32 * std::f32::consts::TAU;
        m.quad(ring(a0, 0.0), ring(a0, height), ring(a1, height), ring(a1, 0.0), side_col);
        m.tri(ring(a1, height), ring(a0, height), top, cap_col);
        m.tri(ring(a0, 0.0), ring(a1, 0.0), bot, cap_col);
    }
}

/// Legs, coat and head shared by the unarmed command figures.
fn body(m: &mut MeshBuilder, u: &Uniform, coat: [f32; 4], boots: bool) {
    let t = Transform::IDENTITY;
    let black = rgb(20, 18, 16);
    let skin = rgb(222, 178, 150);
    let low = if boots { 0.26 } else { 0.22 };
    m.cuboid(&t, Vec3::new(-0.09, low, 0.0), Vec3::new(0.07, low, 0.08), black);
    m.cuboid(&t, Vec3::new(0.09, low, 0.0), Vec3::new(0.07, low, 0.08), black);
    let thigh = if boots { 0.66 } else { 0.6 };
    let th = if boots { 0.13 } else { 0.17 };
    m.cuboid(&t, Vec3::new(-0.09, thigh, 0.0), Vec3::new(0.075, th, 0.085), u.trousers);
    m.cuboid(&t, Vec3::new(0.09, thigh, 0.0), Vec3::new(0.075, th, 0.085), u.trousers);
    m.cuboid(&t, Vec3::new(0.0, 1.06, 0.0), Vec3::new(0.2, 0.3, 0.12), coat);
    m.cuboid(&t, Vec3::new(0.0, 0.8, 0.08), Vec3::new(0.18, 0.08, 0.05), u.facings);
    m.cuboid(&t, Vec3::new(0.0, 1.48, 0.0), Vec3::new(0.1, 0.11, 0.1), skin);
}

const GOLD: (u8, u8, u8) = (214, 176, 70);

/// A company officer: no musket or pack, gold epaulettes and gorget, a sash
/// (crimson for the allies), sword drawn and sloped on the right shoulder.
pub fn officer(u: &Uniform, allied: bool) -> Mesh {
    let mut m = MeshBuilder::default();
    let t = Transform::IDENTITY;
    let gold = rgb(GOLD.0, GOLD.1, GOLD.2);
    let steel = rgb(196, 196, 204);
    body(&mut m, u, u.coat, true);
    // Epaulettes, gorget, sash.
    m.cuboid(&t, Vec3::new(-0.2, 1.34, 0.0), Vec3::new(0.07, 0.025, 0.07), gold);
    m.cuboid(&t, Vec3::new(0.2, 1.34, 0.0), Vec3::new(0.07, 0.025, 0.07), gold);
    m.cuboid(&t, Vec3::new(0.0, 1.3, -0.125), Vec3::new(0.06, 0.03, 0.01), gold);
    let sash = if allied { rgb(150, 24, 40) } else { rgb(240, 238, 228) };
    m.cuboid(&t, Vec3::new(0.0, 0.88, 0.0), Vec3::new(0.205, 0.04, 0.125), sash);
    // Left arm at the scabbard, right arm bent with the sword at the slope.
    m.cuboid(&t, Vec3::new(-0.25, 1.05, 0.0), Vec3::new(0.055, 0.25, 0.06), u.coat);
    let scab = Transform::from_xyz(-0.22, 0.6, 0.08).with_rotation(Quat::from_rotation_x(-0.35));
    m.cuboid(&scab, Vec3::ZERO, Vec3::new(0.015, 0.3, 0.02), rgb(30, 26, 22));
    let arm = Transform::from_xyz(0.26, 1.08, -0.08).with_rotation(Quat::from_rotation_x(0.5));
    m.cuboid(&arm, Vec3::ZERO, Vec3::new(0.055, 0.22, 0.06), u.coat);
    let sword = Transform::from_xyz(0.27, 1.45, 0.02).with_rotation(Quat::from_rotation_x(-0.35));
    m.cuboid(&sword, Vec3::ZERO, Vec3::new(0.012, 0.42, 0.025), steel);
    m.cuboid(&t, Vec3::new(0.27, 1.02, -0.18), Vec3::new(0.04, 0.012, 0.03), gold);
    let hat = Uniform { hat: u.hat, coat: u.coat, facings: u.facings, trousers: u.trousers, headgear: u.headgear };
    headgear(&mut m, Vec3::new(0.0, 1.48, 0.0), &hat, gold);
    m.build()
}

/// A drummer, drum slung on the left thigh, sticks raised. The drummer's
/// coat is laced across the chest; the allied drummer wears reversed colours
/// (a coat of the facing colour). The sticks and forearms are the only
/// vertices ahead of z = -0.18 above y = 1.02, which the shader beats.
pub fn drummer(u: &Uniform, allied: bool) -> Mesh {
    let mut m = MeshBuilder::default();
    let t = Transform::IDENTITY;
    let coat = if allied { u.facings } else { u.coat };
    let lace = if allied { u.coat } else { rgb(236, 210, 90) };
    body(&mut m, u, coat, false);
    for k in 0..4 {
        m.cuboid(&t, Vec3::new(0.0, 0.92 + k as f32 * 0.1, -0.122), Vec3::new(0.17, 0.018, 0.006), lace);
    }
    // Upper arms down, forearms forward over the drum.
    m.cuboid(&t, Vec3::new(-0.25, 1.12, -0.02), Vec3::new(0.055, 0.16, 0.06), coat);
    m.cuboid(&t, Vec3::new(0.25, 1.12, -0.02), Vec3::new(0.055, 0.16, 0.06), coat);
    m.cuboid(&t, Vec3::new(-0.2, 1.05, -0.14), Vec3::new(0.045, 0.045, 0.12), coat);
    m.cuboid(&t, Vec3::new(0.2, 1.05, -0.14), Vec3::new(0.045, 0.045, 0.12), coat);
    // The drum: brass shell, painted hoops, white head.
    let drum = Transform::from_xyz(-0.04, 0.7, -0.3).with_rotation(Quat::from_rotation_x(-0.25));
    let shell = if allied { u.facings } else { rgb(176, 140, 64) };
    cylinder(&mut m, &drum, Vec3::ZERO, 0.19, 0.3, 8, shell, rgb(236, 232, 220));
    cylinder(&mut m, &drum, Vec3::new(0.0, 0.27, 0.0), 0.2, 0.04, 8, u.coat, rgb(236, 232, 220));
    // Sticks.
    let wood = rgb(150, 112, 70);
    for x in [-0.1f32, 0.1] {
        let s = Transform::from_xyz(x, 1.1, -0.3).with_rotation(Quat::from_rotation_x(-1.1) * Quat::from_rotation_z(x * 2.0));
        m.cuboid(&s, Vec3::ZERO, Vec3::new(0.01, 0.15, 0.01), wood);
    }
    headgear(&mut m, Vec3::new(0.0, 1.48, 0.0), u, lace);
    m.build()
}

/// A French sapper: bearskin, beard, white leather apron, axe on the
/// shoulder. They march at the head of the column.
pub fn sapper(u: &Uniform) -> Mesh {
    let mut m = MeshBuilder::default();
    let t = Transform::IDENTITY;
    body(&mut m, u, u.coat, false);
    m.cuboid(&t, Vec3::new(0.0, 0.85, -0.13), Vec3::new(0.17, 0.33, 0.01), rgb(238, 232, 214));
    m.cuboid(&t, Vec3::new(0.0, 1.4, -0.1), Vec3::new(0.09, 0.06, 0.02), rgb(40, 28, 20));
    m.cuboid(&t, Vec3::new(-0.25, 1.05, -0.02), Vec3::new(0.055, 0.25, 0.06), u.coat);
    m.cuboid(&t, Vec3::new(0.25, 1.05, -0.02), Vec3::new(0.055, 0.25, 0.06), u.coat);
    let haft = Transform::from_xyz(0.3, 1.35, 0.05).with_rotation(Quat::from_rotation_z(-0.25));
    m.cuboid(&haft, Vec3::ZERO, Vec3::new(0.02, 0.45, 0.02), rgb(110, 70, 38));
    m.cuboid(&haft, Vec3::new(0.08, 0.4, 0.0), Vec3::new(0.08, 0.06, 0.01), rgb(170, 170, 176));
    let bearskin = Uniform { coat: u.coat, facings: rgb(200, 40, 40), trousers: u.trousers, hat: rgb(28, 22, 18), headgear: Headgear::Bearskin };
    headgear(&mut m, Vec3::new(0.0, 1.48, 0.0), &bearskin, rgb(200, 40, 40));
    m.build()
}

/// The colour-bearer, both hands up at the pole of `colours` (which stands
/// 0.3 m ahead of him), with no musket.
pub fn colour_bearer(u: &Uniform) -> Mesh {
    let mut m = MeshBuilder::default();
    let t = Transform::IDENTITY;
    body(&mut m, u, u.coat, false);
    m.cuboid(&t, Vec3::new(0.0, 1.08, -0.125), Vec3::new(0.035, 0.27, 0.01), rgb(240, 238, 228));
    let l = Transform::from_xyz(-0.14, 1.15, -0.16).with_rotation(Quat::from_rotation_x(0.9) * Quat::from_rotation_z(-0.4));
    m.cuboid(&l, Vec3::ZERO, Vec3::new(0.05, 0.22, 0.055), u.coat);
    let r = Transform::from_xyz(0.12, 1.0, -0.16).with_rotation(Quat::from_rotation_x(0.9) * Quat::from_rotation_z(0.4));
    m.cuboid(&r, Vec3::ZERO, Vec3::new(0.05, 0.22, 0.055), u.coat);
    headgear(&mut m, Vec3::new(0.0, 1.48, 0.0), u, rgb(GOLD.0, GOLD.1, GOLD.2));
    m.build()
}

/// A mounted field officer in a bicorne: the battalion's chief, the
/// adjutant, a squadron leader or the battery captain.
pub fn mounted_officer(u: &Uniform, horse: [f32; 4]) -> Mesh {
    let mut m = MeshBuilder::default();
    let t = Transform::IDENTITY;
    let black = rgb(20, 18, 16);
    let skin = rgb(222, 178, 150);
    let gold = rgb(GOLD.0, GOLD.1, GOLD.2);
    for (x, z) in [(-0.18, -0.65), (0.18, -0.65), (-0.18, 0.6), (0.18, 0.6)] {
        m.cuboid(&t, Vec3::new(x, 0.42, z), Vec3::new(0.06, 0.42, 0.07), horse);
        m.cuboid(&t, Vec3::new(x, 0.05, z), Vec3::new(0.065, 0.05, 0.075), black);
    }
    m.cuboid(&t, Vec3::new(0.0, 1.1, 0.0), Vec3::new(0.26, 0.28, 0.85), horse);
    let neck = Transform::from_xyz(0.0, 1.45, -0.8).with_rotation(Quat::from_rotation_x(0.7));
    m.cuboid(&neck, Vec3::ZERO, Vec3::new(0.13, 0.36, 0.17), horse);
    m.cuboid(&t, Vec3::new(0.0, 1.72, -1.12), Vec3::new(0.11, 0.12, 0.28), horse);
    m.cuboid(&t, Vec3::new(0.0, 1.1, 0.92), Vec3::new(0.05, 0.3, 0.06), black);
    // Shabraque in the facing colour edged in gold.
    m.cuboid(&t, Vec3::new(0.0, 1.38, 0.15), Vec3::new(0.31, 0.03, 0.4), gold);
    m.cuboid(&t, Vec3::new(0.0, 1.4, 0.15), Vec3::new(0.29, 0.03, 0.37), u.facings);
    // Rider: boots, coat, epaulettes, bicorne.
    m.cuboid(&t, Vec3::new(-0.2, 1.2, 0.0), Vec3::new(0.06, 0.25, 0.09), black);
    m.cuboid(&t, Vec3::new(0.2, 1.2, 0.0), Vec3::new(0.06, 0.25, 0.09), black);
    m.cuboid(&t, Vec3::new(0.0, 1.75, 0.05), Vec3::new(0.19, 0.3, 0.12), u.coat);
    m.cuboid(&t, Vec3::new(-0.19, 2.03, 0.05), Vec3::new(0.07, 0.025, 0.07), gold);
    m.cuboid(&t, Vec3::new(0.19, 2.03, 0.05), Vec3::new(0.07, 0.025, 0.07), gold);
    m.cuboid(&t, Vec3::new(0.0, 2.15, 0.05), Vec3::new(0.1, 0.1, 0.1), skin);
    let hat = Uniform { coat: u.coat, facings: u.facings, trousers: u.trousers, hat: rgb(22, 22, 26), headgear: Headgear::Bicorne };
    headgear(&mut m, Vec3::new(0.0, 2.15, 0.05), &hat, gold);
    m.build()
}

/// A trumpeter on a grey: the cavalry's musician.
pub fn trumpeter(u: &Uniform) -> Mesh {
    let mut m = MeshBuilder::default();
    let grey = rgb(196, 192, 184);
    let rev = Uniform { coat: u.facings, facings: u.coat, trousers: u.trousers, hat: u.hat, headgear: u.headgear };
    let base = horseman(&rev, grey);
    // Append a brass trumpet at the rider's right hip.
    let t = Transform::from_xyz(0.24, 1.6, 0.0).with_rotation(Quat::from_rotation_x(1.2));
    cylinder(&mut m, &t, Vec3::ZERO, 0.04, 0.3, 6, rgb(214, 176, 70), rgb(214, 176, 70));
    merge(base, m.build())
}

/// Two meshes built by `MeshBuilder` as one.
fn merge(mut a: Mesh, b: Mesh) -> Mesh {
    a.merge(&b).expect("same attributes");
    a
}

/// graphics: a man at the bivouac, musket stacked: seated on the ground
/// with his hands out to the fire, or standing.
pub fn camp_man(u: &Uniform, seated: bool) -> Mesh {
    let mut m = MeshBuilder::default();
    let t = Transform::IDENTITY;
    let black = rgb(20, 18, 16);
    let skin = rgb(222, 178, 150);
    if !seated {
        body(&mut m, u, u.coat, false);
        m.cuboid(&t, Vec3::new(-0.24, 1.05, -0.08), Vec3::new(0.055, 0.24, 0.06), u.coat);
        m.cuboid(&t, Vec3::new(0.24, 1.05, -0.08), Vec3::new(0.055, 0.24, 0.06), u.coat);
        headgear(&mut m, Vec3::new(0.0, 1.48, 0.0), u, rgb(240, 238, 228));
        return m.build();
    }
    // Seated: thighs forward along the ground, shins down, back upright.
    for x in [-0.09f32, 0.09] {
        m.cuboid(&t, Vec3::new(x, 0.12, -0.2), Vec3::new(0.075, 0.08, 0.22), u.trousers);
        m.cuboid(&t, Vec3::new(x, 0.1, -0.48), Vec3::new(0.07, 0.1, 0.08), black);
    }
    m.cuboid(&t, Vec3::new(0.0, 0.5, 0.02), Vec3::new(0.2, 0.3, 0.12), u.coat);
    m.cuboid(&t, Vec3::new(0.0, 0.25, 0.1), Vec3::new(0.18, 0.06, 0.05), u.facings);
    // Hands out toward the fire.
    let arm = |x: f32| Transform::from_xyz(x, 0.55, -0.2).with_rotation(Quat::from_rotation_x(1.1));
    m.cuboid(&arm(-0.22), Vec3::ZERO, Vec3::new(0.05, 0.2, 0.055), u.coat);
    m.cuboid(&arm(0.22), Vec3::ZERO, Vec3::new(0.05, 0.2, 0.055), u.coat);
    m.cuboid(&t, Vec3::new(0.0, 0.92, 0.0), Vec3::new(0.1, 0.11, 0.1), skin);
    headgear(&mut m, Vec3::new(0.0, 0.92, 0.0), u, rgb(240, 238, 228));
    m.build()
}

/// graphics: a countryman or townsman in a plain coat and round hat.
pub fn villager(coat: [f32; 4], breeches: [f32; 4], hat: [f32; 4]) -> Mesh {
    let mut m = MeshBuilder::default();
    let t = Transform::IDENTITY;
    let u = Uniform { coat, facings: coat, trousers: breeches, hat, headgear: Headgear::Cap };
    body(&mut m, &u, coat, false);
    m.cuboid(&t, Vec3::new(0.0, 0.86, 0.06), Vec3::new(0.205, 0.12, 0.1), coat);
    m.cuboid(&t, Vec3::new(-0.24, 1.05, 0.0), Vec3::new(0.055, 0.25, 0.06), coat);
    m.cuboid(&t, Vec3::new(0.24, 1.05, 0.0), Vec3::new(0.055, 0.25, 0.06), coat);
    // Round hat: brim and crown.
    m.cuboid(&t, Vec3::new(0.0, 1.6, 0.0), Vec3::new(0.17, 0.015, 0.17), hat);
    m.cuboid(&t, Vec3::new(0.0, 1.67, 0.0), Vec3::new(0.1, 0.07, 0.1), hat);
    m.build()
}

/// graphics: a countrywoman: long skirt, apron, shawl and white cap.
pub fn countrywoman(dress: [f32; 4], shawl: [f32; 4]) -> Mesh {
    let mut m = MeshBuilder::default();
    let t = Transform::IDENTITY;
    let skin = rgb(222, 178, 150);
    let white = rgb(236, 232, 220);
    // The skirt as a faceted cone frustum to the ground, with an apron.
    let n = 8;
    for k in 0..n {
        let a0 = k as f32 / n as f32 * std::f32::consts::TAU;
        let a1 = (k + 1) as f32 / n as f32 * std::f32::consts::TAU;
        let p = |a: f32, r: f32, y: f32| Vec3::new(a.cos() * r, y, a.sin() * r);
        m.quad(p(a0, 0.3, 0.02), p(a0, 0.17, 0.9), p(a1, 0.17, 0.9), p(a1, 0.3, 0.02), dress);
    }
    m.cuboid(&t, Vec3::new(0.0, 0.55, -0.24), Vec3::new(0.14, 0.33, 0.01), white);
    m.cuboid(&t, Vec3::new(0.0, 1.1, 0.0), Vec3::new(0.17, 0.22, 0.11), shawl);
    m.cuboid(&t, Vec3::new(-0.2, 1.02, 0.0), Vec3::new(0.05, 0.22, 0.055), shawl);
    m.cuboid(&t, Vec3::new(0.2, 1.02, 0.0), Vec3::new(0.05, 0.22, 0.055), shawl);
    m.cuboid(&t, Vec3::new(0.0, 1.43, 0.0), Vec3::new(0.095, 0.105, 0.095), skin);
    m.cuboid(&t, Vec3::new(0.0, 1.52, 0.02), Vec3::new(0.11, 0.06, 0.11), white);
    m.build()
}
