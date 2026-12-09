//! Powder smoke as a field: every shot puts smoke into a coarse grid over the
//! battlefield; the wind carries it, it spreads and thins. The same field
//! widens a firer's aim, hides units from spotters, and is what the renderer
//! draws, so the smoke you see is the smoke that blinds.
//!
//! Integer densities and whole-cell shifts keep it deterministic.

use crate::Sim;
use rl_core::{Fx, ONE, Rng, Stream, V2, ZERO, fx, fxi, stream_seed};

/// Cell edge, metres.
pub const CELL_M: i64 = 16;
/// Cells per side: 160 × 16 m = 2.56 km square.
pub const N: usize = 160;
/// Density at which one cell of path hides everything behind it.
pub const OPAQUE: u32 = 1000;
/// Most smoke one cell can hold.
pub const CAP: u16 = 1600;
/// Smoke from one musket shot and one gun round.
pub const MUSKET_PUFF: u32 = 9;
pub const GUN_PUFF: u32 = 1000;

#[derive(Clone, Debug)]
pub struct SmokeField {
    /// World position of cell (0, 0)'s corner, metres.
    pub corner: (i64, i64),
    pub d: Vec<u16>,
    /// Wind, metres per second (blowing toward).
    pub wind: V2,
    /// Drift carried over until it makes a whole cell.
    acc: V2,
    /// Bounding box of cells that may hold smoke: x0, y0, x1, y1 (inclusive).
    bbox: Option<(usize, usize, usize, usize)>,
}

impl SmokeField {
    pub fn new(centre: V2, seed: u64) -> SmokeField {
        let mut rng = Rng::new(stream_seed(seed, Stream::Weather, 0));
        // A light breeze from anywhere, 0.6 to 3 m/s.
        // Direction from a point in the unit square, so no float trig.
        let mut dir = V2::ZERO;
        while dir.len() < fx(2, 10) {
            dir = V2::new(rng.unit() * fxi(2) - ONE, rng.unit() * fxi(2) - ONE);
        }
        let speed = fx(6, 10) + rng.unit() * fx(24, 10);
        let wind = dir.norm().scale(speed);
        let mut f = SmokeField { corner: (0, 0), d: vec![0; N * N], wind, acc: V2::ZERO, bbox: None };
        f.recentre(centre);
        f
    }

    /// Move the grid to centre on `p`. Clears it.
    pub fn recentre(&mut self, p: V2) {
        let half = (N as i64 * CELL_M) / 2;
        self.corner = (p.x.to_num::<i64>() - half, p.y.to_num::<i64>() - half);
        self.d.iter_mut().for_each(|v| *v = 0);
        self.bbox = None;
    }

    fn cell(&self, p: V2) -> Option<(usize, usize)> {
        let x = (p.x.to_num::<i64>() - self.corner.0).div_euclid(CELL_M);
        let y = (p.y.to_num::<i64>() - self.corner.1).div_euclid(CELL_M);
        (x >= 0 && y >= 0 && (x as usize) < N && (y as usize) < N).then_some((x as usize, y as usize))
    }

    /// World centre of cell (x, y), metres (for drawing).
    pub fn cell_centre(&self, x: usize, y: usize) -> (f32, f32) {
        (
            (self.corner.0 + x as i64 * CELL_M + CELL_M / 2) as f32,
            (self.corner.1 + y as i64 * CELL_M + CELL_M / 2) as f32,
        )
    }

    pub fn at(&self, p: V2) -> u16 {
        self.cell(p).map_or(0, |(x, y)| self.d[y * N + x])
    }

    pub fn emit(&mut self, p: V2, amount: u32) {
        let Some((x, y)) = self.cell(p) else { return };
        let v = &mut self.d[y * N + x];
        *v = (*v as u32 + amount).min(CAP as u32) as u16;
        self.bbox = Some(match self.bbox {
            None => (x, y, x, y),
            Some((x0, y0, x1, y1)) => (x0.min(x), y0.min(y), x1.max(x), y1.max(y)),
        });
    }

    /// How much smoke lies between `a` and `b`, 0 (clear) to 1 (blind).
    pub fn obscuration(&self, a: V2, b: V2) -> Fx {
        if self.bbox.is_none() {
            return ZERO;
        }
        let len = a.dist(b);
        let steps = (len / fxi(CELL_M)).to_num::<i64>().clamp(1, 200);
        let mut sum = 0u32;
        for i in 0..=steps {
            sum += self.at(a + (b - a).scale(fx(i, steps))) as u32;
        }
        // Each sample stands for one cell of path (the ends count half).
        let total = fxi(sum as i64) * len / fxi(CELL_M) / fxi(steps + 1);
        (total / fxi(OPAQUE as i64)).min(ONE)
    }

    /// One tick: thin, spread (every 8th tick, 2 s), and drift with the wind.
    pub fn step(&mut self, tick: u64, ticks_per_sec: i64) {
        let Some((x0, y0, x1, y1)) = self.bbox else { return };
        // Grow the box by one for spreading; clamp to the grid.
        let (x0, y0) = (x0.saturating_sub(1), y0.saturating_sub(1));
        let (x1, y1) = ((x1 + 1).min(N - 1), (y1 + 1).min(N - 1));
        let mut any = false;
        let (mut nx0, mut ny0, mut nx1, mut ny1) = (N, N, 0, 0);
        if tick.is_multiple_of(8) {
            // Spread: each cell keeps half, gives an eighth to each neighbour.
            let old = self.d.clone();
            let get = |x: isize, y: isize| -> u32 {
                if x < 0 || y < 0 || x as usize >= N || y as usize >= N { 0 } else { old[y as usize * N + x as usize] as u32 }
            };
            for y in y0..=y1 {
                for x in x0..=x1 {
                    let (xi, yi) = (x as isize, y as isize);
                    let v = (get(xi, yi) * 4 + get(xi - 1, yi) + get(xi + 1, yi) + get(xi, yi - 1) + get(xi, yi + 1)) / 8;
                    self.d[y * N + x] = v as u16;
                }
            }
        }
        for y in y0..=y1 {
            for x in x0..=x1 {
                let v = &mut self.d[y * N + x];
                // Half-life about 45 s at 4 ticks per second.
                *v -= *v / 256;
                // Wisps too thin to see are gone.
                if *v < 6 {
                    *v = 0;
                }
                if *v > 0 {
                    any = true;
                    (nx0, ny0, nx1, ny1) = (nx0.min(x), ny0.min(y), nx1.max(x), ny1.max(y));
                }
            }
        }
        self.bbox = any.then_some((nx0, ny0, nx1, ny1));
        // Drift: carry the wind until it adds up to a whole cell.
        self.acc += self.wind.scale(fx(1, ticks_per_sec));
        let c = fxi(CELL_M);
        let (mut sx, mut sy) = (0i64, 0i64);
        while self.acc.x >= c { self.acc.x -= c; sx += 1; }
        while self.acc.x <= -c { self.acc.x += c; sx -= 1; }
        while self.acc.y >= c { self.acc.y -= c; sy += 1; }
        while self.acc.y <= -c { self.acc.y += c; sy -= 1; }
        if (sx, sy) != (0, 0) && self.bbox.is_some() {
            self.shift(sx, sy);
        }
    }

    fn shift(&mut self, sx: i64, sy: i64) {
        let old = std::mem::replace(&mut self.d, vec![0; N * N]);
        let mut bb: Option<(usize, usize, usize, usize)> = None;
        let Some((x0, y0, x1, y1)) = self.bbox else { return };
        for y in y0..=y1 {
            for x in x0..=x1 {
                let v = old[y * N + x];
                if v == 0 {
                    continue;
                }
                let (nx, ny) = (x as i64 + sx, y as i64 + sy);
                if nx < 0 || ny < 0 || nx as usize >= N || ny as usize >= N {
                    continue;
                }
                let (nx, ny) = (nx as usize, ny as usize);
                self.d[ny * N + nx] = v;
                bb = Some(match bb {
                    None => (nx, ny, nx, ny),
                    Some((a, b, c, d)) => (a.min(nx), b.min(ny), c.max(nx), d.max(ny)),
                });
            }
        }
        self.bbox = bb;
    }

    /// Cells holding smoke, densest first, at most `max` (for drawing).
    pub fn densest(&self, max: usize, min: u16) -> Vec<(usize, usize, u16)> {
        let Some((x0, y0, x1, y1)) = self.bbox else { return Vec::new() };
        let mut v: Vec<(usize, usize, u16)> = Vec::new();
        for y in y0..=y1 {
            for x in x0..=x1 {
                let d = self.d[y * N + x];
                if d >= min {
                    v.push((x, y, d));
                }
            }
        }
        v.sort_unstable_by_key(|c| std::cmp::Reverse(c.2));
        v.truncate(max);
        v
    }

    /// No smoke anywhere.
    pub fn clear(&self) -> bool {
        self.bbox.is_none()
    }

    pub fn total(&self) -> u64 {
        self.d.iter().map(|&v| v as u64).sum()
    }
}

impl Sim {
    pub(crate) fn smoke_step(&mut self) {
        let tick = self.tick;
        self.smoke.step(tick, crate::TICKS_PER_SEC);
    }
}
