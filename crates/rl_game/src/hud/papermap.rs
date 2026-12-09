//! The island as an engraved paper map of about 1810: laid paper with grain
//! and foxing, the sea washed in blue along the coast with ripple lines drawn
//! parallel to the shore, hachured hills, hand-tinted woods, fields and
//! marsh, rivers and roads in ink, towns in carmine, a ruled border with a
//! degree scale and a compass rose. The campaign map screen draws it large,
//! the survey in the corner small.
//!
//! Pure CPU work on an RGBA buffer, so it runs off the main thread and tests
//! can render it without a GPU. Town names, the cartouche and the armies are
//! laid over it by the screens that show it.

use rl_world::{Ground, World};

/// The palette of the paper map (sRGB 0..1). The 3D map band can borrow it
/// to match.
pub mod ink {
    pub const PAPER: [f32; 3] = [0.925, 0.878, 0.757];
    pub const PAPER_DARK: [f32; 3] = [0.80, 0.70, 0.52];
    pub const INK: [f32; 3] = [0.20, 0.15, 0.10];
    pub const SEPIA: [f32; 3] = [0.38, 0.27, 0.16];
    pub const SEA_WASH: [f32; 3] = [0.62, 0.74, 0.76];
    pub const WATER_INK: [f32; 3] = [0.30, 0.44, 0.54];
    pub const WOOD_WASH: [f32; 3] = [0.66, 0.74, 0.52];
    pub const WOOD_INK: [f32; 3] = [0.28, 0.36, 0.20];
    pub const FIELD_WASH: [f32; 3] = [0.90, 0.80, 0.56];
    pub const MARSH_WASH: [f32; 3] = [0.68, 0.76, 0.66];
    pub const HEATH_WASH: [f32; 3] = [0.80, 0.72, 0.60];
    pub const ROCK_WASH: [f32; 3] = [0.74, 0.70, 0.64];
    pub const TOWN: [f32; 3] = [0.66, 0.20, 0.16];
    pub const ROAD: [f32; 3] = [0.40, 0.24, 0.13];
}

/// What to draw.
#[derive(Clone, Copy, Debug)]
pub struct Style {
    /// Pixels per side.
    pub n: usize,
    /// The ruled border, degree scale and compass rose.
    pub frame: bool,
}

/// A floating-point RGB canvas with ink-style blending.
pub struct Canvas {
    pub n: usize,
    px: Vec<[f32; 3]>,
}

impl Canvas {
    fn new(n: usize) -> Canvas {
        Canvas {
            n,
            px: vec![ink::PAPER; n * n],
        }
    }

    /// Lay colour `c` over a pixel with coverage `a` (0..1).
    pub fn blend(&mut self, x: i32, y: i32, c: [f32; 3], a: f32) {
        if x < 0 || y < 0 || x >= self.n as i32 || y >= self.n as i32 || a <= 0.0 {
            return;
        }
        let p = &mut self.px[y as usize * self.n + x as usize];
        let a = a.min(1.0);
        for k in 0..3 {
            p[k] += (c[k] - p[k]) * a;
        }
    }

    /// Ink multiplies into the paper, as real ink does: dark stays dark.
    pub fn ink(&mut self, x: i32, y: i32, c: [f32; 3], a: f32) {
        if x < 0 || y < 0 || x >= self.n as i32 || y >= self.n as i32 || a <= 0.0 {
            return;
        }
        let p = &mut self.px[y as usize * self.n + x as usize];
        let a = a.min(1.0);
        for k in 0..3 {
            let m = p[k] * (c[k] / ink::PAPER[k]).min(1.0);
            p[k] += (m - p[k]) * a;
        }
    }

    /// A pen stroke from `a` to `b` of width `w` pixels, anti-aliased.
    pub fn stroke(&mut self, a: (f32, f32), b: (f32, f32), w: f32, c: [f32; 3], alpha: f32) {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len2 = dx * dx + dy * dy;
        let r = w * 0.5;
        let x0 = (a.0.min(b.0) - r - 1.0).floor() as i32;
        let x1 = (a.0.max(b.0) + r + 1.0).ceil() as i32;
        let y0 = (a.1.min(b.1) - r - 1.0).floor() as i32;
        let y1 = (a.1.max(b.1) + r + 1.0).ceil() as i32;
        for y in y0..=y1 {
            for x in x0..=x1 {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let t = if len2 > 0.0 {
                    (((px - a.0) * dx + (py - a.1) * dy) / len2).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let (qx, qy) = (a.0 + dx * t - px, a.1 + dy * t - py);
                let d = (qx * qx + qy * qy).sqrt();
                let cov = (r + 0.5 - d).clamp(0.0, 1.0);
                self.ink(x, y, c, cov * alpha);
            }
        }
    }

    /// A polyline.
    pub fn path(&mut self, pts: &[(f32, f32)], w: f32, c: [f32; 3], alpha: f32) {
        for s in pts.windows(2) {
            self.stroke(s[0], s[1], w, c, alpha);
        }
    }

    /// A filled disc.
    pub fn disc(&mut self, cx: f32, cy: f32, r: f32, c: [f32; 3], alpha: f32) {
        for y in (cy - r - 1.0) as i32..=(cy + r + 1.0) as i32 {
            for x in (cx - r - 1.0) as i32..=(cx + r + 1.0) as i32 {
                let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
                self.ink(x, y, c, (r + 0.5 - d).clamp(0.0, 1.0) * alpha);
            }
        }
    }

    /// A filled rectangle (axis-aligned).
    pub fn rect(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, c: [f32; 3], alpha: f32) {
        for y in y0.floor() as i32..y1.ceil() as i32 {
            for x in x0.floor() as i32..x1.ceil() as i32 {
                self.ink(x, y, c, alpha);
            }
        }
    }

    pub fn into_rgba(self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.n * self.n * 4);
        for p in self.px {
            for v in p {
                out.push((v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
            }
            out.push(255);
        }
        out
    }
}

/// Integer hash to 0..1, for grain and jitter (deterministic: the same
/// island always gets the same drawing).
fn hash(x: i32, y: i32, k: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x8da6_b343)
        ^ (y as u32).wrapping_mul(0xd816_3841)
        ^ k.wrapping_mul(0xcb1a_b31f);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    h ^= h >> 15;
    (h & 0xffff) as f32 / 65535.0
}

/// Smooth value noise at `scale` pixels.
fn smooth(x: f32, y: f32, scale: f32, k: u32) -> f32 {
    let (fx, fy) = (x / scale, y / scale);
    let (ix, iy) = (fx.floor() as i32, fy.floor() as i32);
    let (tx, ty) = (fx - ix as f32, fy - iy as f32);
    let s = |t: f32| t * t * (3.0 - 2.0 * t);
    let (sx, sy) = (s(tx), s(ty));
    let a = hash(ix, iy, k) + (hash(ix + 1, iy, k) - hash(ix, iy, k)) * sx;
    let b = hash(ix, iy + 1, k) + (hash(ix + 1, iy + 1, k) - hash(ix, iy + 1, k)) * sx;
    a + (b - a) * sy
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Wash {
    Sea,
    Lake,
    Plain,
    Wood,
    Field,
    Marsh,
    Heath,
    Rock,
    Town,
}

fn wash_of(g: Ground) -> Wash {
    match g {
        Ground::Sea => Wash::Sea,
        Ground::Lake => Wash::Lake,
        Ground::Forest | Ground::Orchard => Wash::Wood,
        Ground::Field | Ground::Pasture => Wash::Field,
        Ground::Marsh | Ground::Swamp => Wash::Marsh,
        Ground::Heath | Ground::Alpine => Wash::Heath,
        Ground::Rock => Wash::Rock,
        Ground::Town => Wash::Town,
        _ => Wash::Plain,
    }
}

/// Map pixel of a world point (row 0 is the north edge), inside the frame.
pub fn to_px(world: &World, style: Style, x: f32, y: f32) -> (f32, f32) {
    let (m, inner) = margins(style);
    let size = world.size_m() as f32;
    (m + x / size * inner, m + (1.0 - y / size) * inner)
}

/// World point of a map pixel (the inverse of [`to_px`]).
pub fn from_px(world: &World, style: Style, px: f32, py: f32) -> (f32, f32) {
    let (m, inner) = margins(style);
    let size = world.size_m() as f32;
    (((px - m) / inner) * size, (1.0 - (py - m) / inner) * size)
}

/// The frame's margin and the drawn island's side, in pixels.
fn margins(style: Style) -> (f32, f32) {
    let n = style.n as f32;
    let m = if style.frame {
        (n * 0.045).round()
    } else {
        0.0
    };
    (m, n - 2.0 * m)
}

/// Draw the island.
pub fn draw(world: &World, style: Style) -> Vec<u8> {
    let n = style.n;
    let nf = n as f32;
    let k = nf / 1024.0; // detail scale: 1 at the big map
    let mut cv = Canvas::new(n);
    let (m, inner) = margins(style);
    let size = world.size_m() as f32;
    let mpp = size / inner; // metres per pixel

    // Paper: fine grain, a coarser cloudiness, foxing spots, darker edges.
    for y in 0..n as i32 {
        for x in 0..n as i32 {
            let g = hash(x, y, 1) - 0.5;
            let cloud = smooth(x as f32, y as f32, 90.0 * k.max(0.3), 2) - 0.5;
            let edge = {
                let ex = (x as f32 / nf - 0.5).abs() * 2.0;
                let ey = (y as f32 / nf - 0.5).abs() * 2.0;
                (ex.max(ey) - 0.75).max(0.0) * 4.0
            };
            let fox = (smooth(x as f32, y as f32, 31.0 * k.max(0.3), 3) * 0.55
                + smooth(x as f32, y as f32, 9.0 * k.max(0.3), 9) * 0.45
                - 0.74)
                .max(0.0)
                * 1.8;
            let t = (cloud * 0.10 + edge * 0.35 + fox).clamp(0.0, 1.0);
            let c: [f32; 3] = std::array::from_fn(|i| {
                ink::PAPER[i] + (ink::PAPER_DARK[i] - ink::PAPER[i]) * t + g * 0.025
            });
            cv.px[y as usize * n + x as usize] = c;
        }
    }

    // Sample the island at pixel centres.
    let at = |i: usize, j: usize| {
        let (x, y) = from_px(world, style, i as f32 + 0.5, j as f32 + 0.5);
        (x, y)
    };
    let inside = |i: i32, j: i32| -> bool {
        let (x, y) = (i as f32 + 0.5, j as f32 + 0.5);
        x >= m && y >= m && x < m + inner && y < m + inner
    };
    let mut h = vec![0f32; n * n];
    let mut wash = vec![Wash::Sea; n * n];
    for j in 0..n {
        for i in 0..n {
            if !inside(i as i32, j as i32) {
                continue;
            }
            let (x, y) = at(i, j);
            let xs = x.clamp(0.0, size - 1.0);
            let ys = y.clamp(0.0, size - 1.0);
            h[j * n + i] = world.height_f32(xs, ys);
            let g = world.ground_at_m(xs as i64, ys as i64);
            wash[j * n + i] = if h[j * n + i] <= 0.0 && g != Ground::Lake {
                Wash::Sea
            } else {
                wash_of(g)
            };
        }
    }
    let land = |w: Wash| !matches!(w, Wash::Sea);

    // Distance from the shore, out to sea (chamfer 3-4, in pixels).
    let far = 1e6f32;
    let mut d = vec![far; n * n];
    for (idx, w) in wash.iter().enumerate() {
        if land(*w) {
            d[idx] = 0.0;
        }
    }
    let pass = |d: &mut Vec<f32>,
                order: &mut dyn Iterator<Item = (usize, usize)>,
                nb: &[(i32, i32, f32)]| {
        for (i, j) in order {
            let mut best = d[j * n + i];
            for &(di, dj, c) in nb {
                let (a, b) = (i as i32 + di, j as i32 + dj);
                if a >= 0 && b >= 0 && a < n as i32 && b < n as i32 {
                    best = best.min(d[b as usize * n + a as usize] + c);
                }
            }
            d[j * n + i] = best;
        }
    };
    pass(
        &mut d,
        &mut (0..n).flat_map(|j| (0..n).map(move |i| (i, j))),
        &[(-1, 0, 1.0), (0, -1, 1.0), (-1, -1, 1.414), (1, -1, 1.414)],
    );
    pass(
        &mut d,
        &mut (0..n).rev().flat_map(|j| (0..n).rev().map(move |i| (i, j))),
        &[(1, 0, 1.0), (0, 1, 1.0), (1, 1, 1.414), (-1, 1, 1.414)],
    );

    // Washes: sea tinted along the coast, colour laid lightly on the land
    // with a hand's unevenness.
    let band = 26.0 * k.max(0.35);
    for j in 0..n {
        for i in 0..n {
            if !inside(i as i32, j as i32) {
                continue;
            }
            let idx = j * n + i;
            let wob = smooth(i as f32, j as f32, 14.0 * k.max(0.3), 4);
            let (c, a) = match wash[idx] {
                Wash::Sea => {
                    let t = 1.0 - (d[idx] / (band * (0.8 + 0.4 * wob))).clamp(0.0, 1.0);
                    (ink::SEA_WASH, 0.16 + 0.5 * t * t)
                }
                Wash::Lake => (ink::SEA_WASH, 0.65),
                Wash::Plain => (ink::FIELD_WASH, 0.10),
                Wash::Wood => (ink::WOOD_WASH, 0.55 + 0.15 * wob),
                Wash::Field => (ink::FIELD_WASH, 0.30 + 0.15 * wob),
                Wash::Marsh => (ink::MARSH_WASH, 0.55),
                Wash::Heath => (ink::HEATH_WASH, 0.35),
                Wash::Rock => (ink::ROCK_WASH, 0.55),
                Wash::Town => (ink::TOWN, 0.30),
            };
            cv.blend(i as i32, j as i32, c, a);
        }
    }

    // Ripple lines off the coast, each a little fainter.
    let ripples: &[(f32, f32)] = &[
        (2.5, 0.55),
        (5.5, 0.42),
        (9.5, 0.30),
        (15.0, 0.20),
        (22.0, 0.12),
    ];
    for j in 0..n {
        for i in 0..n {
            let idx = j * n + i;
            if wash[idx] != Wash::Sea || !inside(i as i32, j as i32) {
                continue;
            }
            for &(r, a) in ripples {
                let r = r * k.max(0.4);
                let cov = (1.0 - (d[idx] - r).abs() / (0.55 * k.max(0.6))).clamp(0.0, 1.0);
                if cov > 0.0 {
                    cv.ink(i as i32, j as i32, ink::WATER_INK, cov * a);
                }
            }
        }
    }

    // Hachures: short strokes down the fall line, heavier where the slope is
    // steeper and on the side away from a light in the north-west.
    let step = (6.0 * k).max(3.0);
    let mut gy = m;
    let mut row = 0;
    while gy < m + inner {
        let mut gx = m + if row % 2 == 1 { step * 0.5 } else { 0.0 };
        while gx < m + inner {
            let jx = gx + (hash(gx as i32, gy as i32, 5) - 0.5) * step * 0.6;
            let jy = gy + (hash(gx as i32, gy as i32, 6) - 0.5) * step * 0.6;
            let (wx, wy) = from_px(world, style, jx, jy);
            if wx > 0.0 && wy > 0.0 && wx < size && wy < size {
                let here = world.height_f32(wx, wy);
                if here > 2.0 {
                    let e = mpp * 1.5;
                    let dx =
                        (world.height_f32(wx + e, wy) - world.height_f32(wx - e, wy)) / (2.0 * e);
                    let dy =
                        (world.height_f32(wx, wy + e) - world.height_f32(wx, wy - e)) / (2.0 * e);
                    let slope = (dx * dx + dy * dy).sqrt();
                    if slope > 0.035 {
                        // Downhill in map pixels (y grows south).
                        let (ux, uy) = (-dx / slope, dy / slope);
                        let len = step * (0.45 + (slope * 2.5).min(0.6));
                        let shade = 0.5 + 0.5 * (ux * 0.7 + uy * 0.7).clamp(-1.0, 1.0); // facing SE: darker
                        let a = ((slope - 0.035) * 3.2).clamp(0.0, 1.0) * (0.35 + 0.55 * shade);
                        let w = (0.55 + slope * 1.2).min(1.3) * k.max(0.6);
                        let c = if here > 450.0 { ink::INK } else { ink::SEPIA };
                        cv.stroke(
                            (jx - ux * len * 0.5, jy - uy * len * 0.5),
                            (jx + ux * len * 0.5, jy + uy * len * 0.5),
                            w,
                            c,
                            a,
                        );
                    }
                }
            }
            gx += step;
        }
        gy += step * 0.87;
        row += 1;
    }

    // Wood symbols: little round trees with a shadow, scattered through
    // the woods; marsh as tufts of short lines.
    let tstep = (7.0 * k).max(3.5);
    let mut ty = m;
    while ty < m + inner {
        let mut tx = m;
        while tx < m + inner {
            let jx = tx + (hash(tx as i32, ty as i32, 7) - 0.5) * tstep * 0.8;
            let jy = ty + (hash(tx as i32, ty as i32, 8) - 0.5) * tstep * 0.8;
            let (i, j) = (jx as usize, jy as usize);
            if i < n && j < n {
                match wash[j * n + i] {
                    Wash::Wood if k >= 0.5 => {
                        let r = 1.6 * k;
                        cv.stroke(
                            (jx, jy + r),
                            (jx, jy + r * 2.0),
                            0.7 * k,
                            ink::WOOD_INK,
                            0.8,
                        );
                        cv.disc(jx + 0.4 * k, jy + 0.4 * k, r, ink::WOOD_INK, 0.35);
                        cv.disc(jx, jy, r * 0.8, ink::WOOD_WASH, 0.5);
                        circle(&mut cv, jx, jy, r, 0.6 * k, ink::WOOD_INK, 0.85);
                    }
                    Wash::Wood => cv.disc(jx, jy, 0.8, ink::WOOD_INK, 0.6),
                    Wash::Marsh => {
                        let l = 2.2 * k.max(0.5);
                        for o in [-1.0f32, 0.0, 1.0] {
                            cv.stroke(
                                (jx - l + o * 0.3, jy + o * 1.2 * k),
                                (jx + l + o * 0.3, jy + o * 1.2 * k),
                                0.5 * k.max(0.6),
                                ink::WATER_INK,
                                0.6,
                            );
                        }
                    }
                    _ => {}
                }
            }
            tx += tstep;
        }
        ty += tstep;
    }

    // The coast and lake shores: a firm ink line.
    for j in 1..n - 1 {
        for i in 1..n - 1 {
            let idx = j * n + i;
            if !land(wash[idx]) && wash[idx] != Wash::Lake {
                continue;
            }
            let water = |w: Wash| matches!(w, Wash::Sea | Wash::Lake);
            let me = water(wash[idx]);
            let edge = [(1, 0), (0, 1), (-1, 0), (0, -1)].iter().any(|&(a, b)| {
                let o = wash[(j as i32 + b) as usize * n + (i as i32 + a) as usize];
                water(o) != me
            });
            if edge && !me {
                cv.ink(i as i32, j as i32, ink::INK, 0.85);
            }
        }
    }

    // Rivers, widening toward the mouth.
    let p = |x: f32, y: f32| to_px(world, style, x, y);
    for r in &world.rivers {
        let pts: Vec<(f32, f32, f32)> = r
            .pts
            .iter()
            .map(|q| {
                let (x, y) = p(q.x as f32, q.y as f32);
                (x, y, q.w as f32)
            })
            .collect();
        for s in pts.windows(2) {
            let w = (0.5 + s[1].2 / mpp * 1.2).clamp(0.5, 2.4) * k.max(0.6);
            let line = wobble(&[(s[0].0, s[0].1), (s[1].0, s[1].1)], 0.8 * k.max(0.4), 11);
            cv.path(&line, w, ink::WATER_INK, 0.9);
        }
    }

    // Roads: highways as a double line, roads as one.
    for (r, kind) in world.roads.iter().zip(&world.road_kind) {
        let pts: Vec<(f32, f32)> = r
            .iter()
            .map(|v| {
                let (x, y) = v.to_f32();
                p(x, y)
            })
            .collect();
        let pts = wobble(&pts, 0.5 * k.max(0.4), 12);
        if *kind >= 3 && k >= 0.5 {
            cv.path(&pts, 2.6 * k, ink::ROAD, 0.85);
            // The paper between the two lines.
            for s in pts.windows(2) {
                lighten(&mut cv, s[0], s[1], 1.0 * k);
            }
        } else {
            cv.path(&pts, (0.9 * k).max(0.6), ink::ROAD, 0.75);
        }
    }

    // Bridges: a short bar across the river.
    if k >= 0.5 {
        for b in &world.bridges {
            let (x, y) = p(b.x as f32, b.y as f32);
            let (dx, dy) = (b.dx as f32 / 1024.0, -(b.dy as f32) / 1024.0);
            let (nx, ny) = (-dy, dx);
            for s in [-1.0f32, 1.0] {
                let o = (x + nx * s * 1.6 * k, y + ny * s * 1.6 * k);
                cv.stroke(
                    (o.0 - dx * 3.0 * k, o.1 - dy * 3.0 * k),
                    (o.0 + dx * 3.0 * k, o.1 + dy * 3.0 * k),
                    0.8 * k,
                    ink::INK,
                    0.9,
                );
            }
        }
    }

    // Towns: blocks of carmine with an ink edge; the capital walled.
    for s in &world.settlements {
        let (x, y) = s.pos.to_f32();
        let (cx, cy) = p(x, y);
        let r = match s.rank {
            0 if s.city => 7.0,
            0 => 4.5,
            1 => 2.6,
            _ => 1.5,
        } * k.max(0.45);
        // A few houses around the centre.
        let houses = match s.rank {
            0 => 9,
            1 => 5,
            _ => 3,
        };
        for h in 0..houses {
            let a = hash(x as i32, y as i32, 20 + h) * std::f32::consts::TAU;
            let rr = if h == 0 {
                0.0
            } else {
                r * (0.3 + 0.7 * hash(x as i32, y as i32, 40 + h))
            };
            let (hx, hy) = (cx + a.cos() * rr, cy + a.sin() * rr);
            let hs = (r * 0.38).max(1.0);
            cv.rect(hx - hs, hy - hs, hx + hs, hy + hs, ink::TOWN, 0.85);
            outline(
                &mut cv,
                hx - hs,
                hy - hs,
                hx + hs,
                hy + hs,
                0.5 * k.max(0.8),
                ink::INK,
                0.8,
            );
        }
        if s.fortified || s.city {
            star(&mut cv, cx, cy, r * 1.7, 0.9 * k.max(0.7), ink::INK, 0.9);
        }
    }

    if style.frame {
        frame(&mut cv, m, inner, k);
        compass(&mut cv, m + inner - 70.0 * k, m + 70.0 * k, 46.0 * k, k);
        scale_bar(&mut cv, m + 28.0 * k, m + inner - 34.0 * k, size, inner, k);
    }
    cv.into_rgba()
}

/// A hand's unsteadiness: cut each segment into short pieces and push them
/// sideways by a smooth noise, so long straight runs read as pen work.
fn wobble(pts: &[(f32, f32)], amp: f32, key: u32) -> Vec<(f32, f32)> {
    let mut out = Vec::with_capacity(pts.len() * 2);
    for s in pts.windows(2) {
        let (dx, dy) = (s[1].0 - s[0].0, s[1].1 - s[0].1);
        let len = (dx * dx + dy * dy).sqrt();
        let pieces = (len / 5.0).ceil().max(1.0) as usize;
        let (nx, ny) = if len > 0.0 {
            (-dy / len, dx / len)
        } else {
            (0.0, 0.0)
        };
        for i in 0..pieces {
            let t = i as f32 / pieces as f32;
            let (x, y) = (s[0].0 + dx * t, s[0].1 + dy * t);
            let o = (smooth(x, y, 9.0, key) - 0.5) * 2.0 * amp * if i == 0 { 0.0 } else { 1.0 };
            out.push((x + nx * o, y + ny * o));
        }
    }
    if let Some(&l) = pts.last() {
        out.push(l);
    }
    out
}

/// Lighten the inside of a double-line road back toward paper.
fn lighten(cv: &mut Canvas, a: (f32, f32), b: (f32, f32), w: f32) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let r = w * 0.5;
    for y in (a.1.min(b.1) - r - 1.0) as i32..=(a.1.max(b.1) + r + 1.0) as i32 {
        for x in (a.0.min(b.0) - r - 1.0) as i32..=(a.0.max(b.0) + r + 1.0) as i32 {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let t = if len2 > 0.0 {
                (((px - a.0) * dx + (py - a.1) * dy) / len2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let d = ((a.0 + dx * t - px).powi(2) + (a.1 + dy * t - py).powi(2)).sqrt();
            cv.blend(
                x,
                y,
                [0.93, 0.86, 0.70],
                (r + 0.5 - d).clamp(0.0, 1.0) * 0.9,
            );
        }
    }
}

fn circle(cv: &mut Canvas, cx: f32, cy: f32, r: f32, w: f32, c: [f32; 3], a: f32) {
    let segs = 12;
    for s in 0..segs {
        let t0 = s as f32 / segs as f32 * std::f32::consts::TAU;
        let t1 = (s + 1) as f32 / segs as f32 * std::f32::consts::TAU;
        cv.stroke(
            (cx + t0.cos() * r, cy + t0.sin() * r),
            (cx + t1.cos() * r, cy + t1.sin() * r),
            w,
            c,
            a,
        );
    }
}

fn outline(cv: &mut Canvas, x0: f32, y0: f32, x1: f32, y1: f32, w: f32, c: [f32; 3], a: f32) {
    cv.path(&[(x0, y0), (x1, y0), (x1, y1), (x0, y1), (x0, y0)], w, c, a);
}

/// A bastioned trace: a five-pointed star outline.
fn star(cv: &mut Canvas, cx: f32, cy: f32, r: f32, w: f32, c: [f32; 3], a: f32) {
    let mut pts = vec![];
    for i in 0..=10 {
        let t = i as f32 / 10.0 * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
        let rr = if i % 2 == 0 { r } else { r * 0.62 };
        pts.push((cx + t.cos() * rr, cy + t.sin() * rr));
    }
    cv.path(&pts, w, c, a);
}

/// The neat line, a border of alternate black and white degree bars, and
/// an outer rule.
fn frame(cv: &mut Canvas, m: f32, inner: f32, k: f32) {
    let n = cv.n as f32;
    // Paper outside the neat line is plain.
    let o = m * 0.35;
    let bar = m * 0.18;
    let (a, b) = (m - 1.0, m + inner + 1.0);
    outline(cv, a, a, b, b, 1.6 * k, ink::INK, 1.0);
    let (c0, c1) = (m - bar - 1.0, m + inner + bar + 1.0);
    outline(cv, c0, c0, c1, c1, 1.0 * k, ink::INK, 1.0);
    outline(cv, o, o, n - o, n - o, 2.2 * k, ink::INK, 1.0);
    outline(
        cv,
        o + 4.0 * k,
        o + 4.0 * k,
        n - o - 4.0 * k,
        n - o - 4.0 * k,
        0.7 * k,
        ink::INK,
        0.9,
    );
    // Alternating bars along each side.
    let segs = 24;
    let seg = (inner + 2.0) / segs as f32;
    for s in (0..segs).step_by(2) {
        let t0 = a + s as f32 * seg;
        let t1 = t0 + seg;
        cv.rect(t0, c0, t1, a, ink::INK, 0.9);
        cv.rect(t0, b, t1, c1, ink::INK, 0.9);
        cv.rect(c0, t0, a, t1, ink::INK, 0.9);
        cv.rect(b, t0, c1, t1, ink::INK, 0.9);
    }
    // A faint graticule.
    for g in 1..6 {
        let t = m + inner * g as f32 / 6.0;
        for s in 0..(inner / (6.0 * k)) as i32 {
            if s % 2 == 0 {
                let u = m + s as f32 * 6.0 * k;
                cv.stroke((t, u), (t, u + 3.0 * k), 0.5 * k, ink::SEPIA, 0.35);
                cv.stroke((u, t), (u + 3.0 * k, t), 0.5 * k, ink::SEPIA, 0.35);
            }
        }
    }
}

/// A compass rose: eight points, the north one marked with a fleur.
fn compass(cv: &mut Canvas, cx: f32, cy: f32, r: f32, k: f32) {
    circle(cv, cx, cy, r * 0.62, 0.8 * k, ink::INK, 0.9);
    circle(cv, cx, cy, r * 0.56, 0.5 * k, ink::INK, 0.7);
    for i in 0..16 {
        let t = i as f32 / 16.0 * std::f32::consts::TAU;
        cv.stroke(
            (cx + t.cos() * r * 0.56, cy + t.sin() * r * 0.56),
            (cx + t.cos() * r * 0.62, cy + t.sin() * r * 0.62),
            0.6 * k,
            ink::INK,
            0.9,
        );
    }
    for i in 0..8 {
        let t = i as f32 / 8.0 * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
        let len = if i % 2 == 0 { r } else { r * 0.55 };
        let (ux, uy) = (t.cos(), t.sin());
        let (nx, ny) = (-uy, ux);
        let wbase = if i % 2 == 0 { r * 0.13 } else { r * 0.09 };
        let tip = (cx + ux * len, cy + uy * len);
        let l = (cx + nx * wbase, cy + ny * wbase);
        let rr = (cx - nx * wbase, cy - ny * wbase);
        // Half the point dark, half light, as engravers did.
        fill_tri(cv, (cx, cy), l, tip, ink::INK, 0.9);
        cv.path(&[(cx, cy), rr, tip], 0.6 * k, ink::INK, 0.9);
    }
    // N above the north point.
    let (nx, ny) = (cx, cy - r - 9.0 * k);
    let h = 5.0 * k;
    cv.path(
        &[
            (nx - h * 0.6, ny + h),
            (nx - h * 0.6, ny - h),
            (nx + h * 0.6, ny + h),
            (nx + h * 0.6, ny - h),
        ],
        1.1 * k,
        ink::INK,
        1.0,
    );
}

fn fill_tri(
    cv: &mut Canvas,
    a: (f32, f32),
    b: (f32, f32),
    c: (f32, f32),
    col: [f32; 3],
    alpha: f32,
) {
    let x0 = a.0.min(b.0).min(c.0).floor() as i32;
    let x1 = a.0.max(b.0).max(c.0).ceil() as i32;
    let y0 = a.1.min(b.1).min(c.1).floor() as i32;
    let y1 = a.1.max(b.1).max(c.1).ceil() as i32;
    let e = |p: (f32, f32), q: (f32, f32), x: f32, y: f32| {
        (q.0 - p.0) * (y - p.1) - (q.1 - p.1) * (x - p.0)
    };
    for y in y0..=y1 {
        for x in x0..=x1 {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let (w0, w1, w2) = (e(a, b, px, py), e(b, c, px, py), e(c, a, px, py));
            if (w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0) || (w0 <= 0.0 && w1 <= 0.0 && w2 <= 0.0) {
                cv.ink(x, y, col, alpha);
            }
        }
    }
}

/// A scale of leagues (one league = 4 km, as the French reckoned the
/// common league), in alternate black and white quarters.
fn scale_bar(cv: &mut Canvas, x: f32, y: f32, size_m: f32, inner: f32, k: f32) {
    let league = 4000.0 / size_m * inner;
    let h = 4.0 * k;
    let q = league / 4.0;
    for i in 0..4 {
        let x0 = x + i as f32 * q;
        if i % 2 == 0 {
            cv.rect(x0, y, x0 + q, y + h, ink::INK, 0.9);
        }
    }
    outline(cv, x, y, x + league, y + h, 0.7 * k, ink::INK, 1.0);
    for i in 0..=4 {
        let x0 = x + i as f32 * q;
        cv.stroke((x0, y - 2.0 * k), (x0, y), 0.6 * k, ink::INK, 0.9);
    }
}

/// Where the scale bar is and how long one league is, for its label.
pub fn scale_bar_at(world: &World, style: Style) -> ((f32, f32), f32) {
    let (m, inner) = margins(style);
    let k = style.n as f32 / 1024.0;
    (
        (m + 28.0 * k, m + inner - 34.0 * k),
        4000.0 / world.size_m() as f32 * inner,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use rl_world::WorldParams;

    #[test]
    fn draws_the_island_and_is_deterministic() {
        let world = World::generate(WorldParams {
            seed: 1809,
            size_m: 6_144,
            spacing_m: 16,
        });
        let style = Style {
            n: 256,
            frame: true,
        };
        let a = draw(&world, style);
        let b = draw(&world, style);
        assert_eq!(a.len(), 256 * 256 * 4);
        assert!(a == b, "the same island draws the same map");
        // Not blank paper: ink and washes were laid.
        let distinct: std::collections::BTreeSet<[u8; 3]> = a
            .chunks(4)
            .map(|p| [p[0] / 16, p[1] / 16, p[2] / 16])
            .collect();
        assert!(distinct.len() > 20, "{} tones", distinct.len());
        // Optional: RL_MAP_OUT=dir writes the full-size map for a look.
        if let Ok(dir) = std::env::var("RL_MAP_OUT") {
            let world = World::generate(WorldParams {
                seed: 1809,
                size_m: 12_288,
                spacing_m: 16,
            });
            for (n, frame) in [(1024, true), (256, false)] {
                let img = draw(&world, Style { n, frame });
                let mut ppm = format!("P6 {n} {n} 255\n").into_bytes();
                for p in img.chunks(4) {
                    ppm.extend_from_slice(&p[..3]);
                }
                std::fs::write(format!("{dir}/map_{n}.ppm"), ppm).unwrap();
            }
        }
    }

    #[test]
    fn pixels_and_world_points_round_trip() {
        let world = World::generate(WorldParams {
            seed: 7,
            size_m: 6_144,
            spacing_m: 16,
        });
        let style = Style {
            n: 1024,
            frame: true,
        };
        let (px, py) = to_px(&world, style, 1000.0, 5000.0);
        let (x, y) = from_px(&world, style, px, py);
        assert!((x - 1000.0).abs() < 0.01 && (y - 5000.0).abs() < 0.01);
    }
}
