//! Water: routing, lakes, rivers and soil wetness.
//!
//! Routing runs twice. The first pass finds valleys with enough water to
//! hold a lake and scoops glacial basins into them; the second routes over
//! the scooped ground, so the basins fill to their spill level and become
//! lakes, and every river still reaches the sea. Rivers are traced from the
//! D8 graph as polylines, meandered in the lowlands, widened downstream, then
//! painted and carved into the heightfield, so the sim's ground grid and the
//! renderer's ribbons come from the same line.

use crate::noise::value_noise;
use crate::{Lake, River, RiverPt, World, isqrt, seg_dist2};
use rl_core::{Rng, Stream, stream_seed};
use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// Cells of catchment for a brook; streams and rivers widen from there.
pub(crate) const BROOK_FLOW: u32 = 650;
/// Least water depth (cm) for a filled depression to count as a lake.
const LAKE_DEPTH_CM: i64 = 120;
const LAKE_MIN_CELLS: usize = 140;

/// Channel width in metres for a catchment of `flow` cells.
pub(crate) fn channel_width(flow: u32) -> i64 {
    let s = isqrt(flow as i64);
    ((s - 20) * 2 / 3 + 4).clamp(4, 90)
}

struct Routing {
    filled: Vec<i64>,
    down: Vec<usize>,
    flow: Vec<u32>,
}

impl World {
    /// Priority-flood depression filling (Barnes et al. 2014), D8 receivers
    /// and flow accumulation over the filled surface.
    fn route(&self) -> Routing {
        let n = self.n;
        let mut filled: Vec<i64> = self.height_cm.iter().map(|&h| h as i64).collect();
        let mut done = vec![false; n * n];
        let mut open = BinaryHeap::new();
        for k in 0..n * n {
            let (i, j) = (k % n, k / n);
            if i == 0 || j == 0 || i == n - 1 || j == n - 1 || filled[k] < 0 {
                done[k] = true;
                open.push(Reverse((filled[k], k)));
            }
        }
        while let Some(Reverse((h, k))) = open.pop() {
            let (i, j) = (k % n, k / n);
            for (a, b) in self.neighbours(i, j) {
                let kk = self.idx(a, b);
                if !done[kk] {
                    done[kk] = true;
                    filled[kk] = filled[kk].max(h + 1);
                    open.push(Reverse((filled[kk], kk)));
                }
            }
        }
        let mut order: Vec<usize> = (0..n * n).collect();
        // Highest first; ties broken by index so the order is total.
        order.sort_by_key(|&k| (Reverse(filled[k]), k));
        // Runoff: each cell sheds its rain (hundredths of a default cell's),
        // less what the warmth evaporates.
        let mut acc: Vec<u64> = (0..n * n).map(|k| self.runoff(k)).collect();
        let mut down = vec![usize::MAX; n * n];
        for &k in &order {
            if self.height_cm[k] < 0 {
                continue;
            }
            let (i, j) = (k % n, k / n);
            let mut best = None;
            let mut best_h = filled[k];
            for (a, b) in self.neighbours(i, j) {
                let kk = self.idx(a, b);
                if filled[kk] < best_h {
                    best_h = filled[kk];
                    best = Some(kk);
                }
            }
            if let Some(t) = best {
                down[k] = t;
                acc[t] += acc[k];
            }
        }
        let flow = acc.iter().map(|&a| (a / 100).clamp(1, u32::MAX as u64) as u32).collect();
        Routing { filled, down, flow }
    }

    /// One cell's runoff in hundredths of a default cell's.
    fn runoff(&self, k: usize) -> u64 {
        let rain = self.rain_mm.get(k).copied().unwrap_or(850) as i64;
        let t = self.temp_c10.get(k).copied().unwrap_or(105) as i64;
        let evap = (100 - (t - crate::climate::BASE_TEMP_C10 as i64) / 4).clamp(55, 125);
        (rain * 100 / crate::climate::BASE_RAIN_MM * evap / 100).max(5) as u64
    }

    pub(crate) fn hydrology(&mut self) {
        let first = self.route();
        self.carve_basins(&first.flow);
        let r = self.route();
        self.find_lakes(&r.filled);
        // Hollows too small or shallow to hold a lake silt up into flats,
        // so rivers cross them on the level instead of cutting canals.
        for k in 0..self.n * self.n {
            if self.lake_id[k] == 0 && self.height_cm[k] > 0 && r.filled[k] > self.height_cm[k] as i64 {
                self.height_cm[k] = r.filled[k] as i32;
            }
        }
        self.trace_rivers(&r);
        self.flow = r.flow;
        self.paint_rivers();
        self.wetness();
    }

    /// Scoop bowls into a few upland valleys; the second routing pass fills
    /// them into lakes.
    fn carve_basins(&mut self, flow: &[u32]) {
        let n = self.n;
        let sp = self.params.spacing_m;
        let seed = stream_seed(self.params.seed, Stream::WorldDetail, 20);
        let mut cands: Vec<(i64, usize)> = Vec::new();
        let step = (192 / sp).max(1) as usize;
        for j in (step..n - step).step_by(step) {
            for i in (step..n - step).step_by(step) {
                let k = self.idx(i, j);
                let h = self.height_cm[k] as i64;
                if flow[k] < 900 || !(2_500..45_000).contains(&h) {
                    continue;
                }
                let slope = self.slope_permille(i, j);
                if slope > 140 {
                    continue;
                }
                let score = isqrt(flow[k] as i64) * 20 - slope * 6 + rl_core::lattice(seed, i as i64, j as i64) / 32;
                cands.push((score, k));
            }
        }
        cands.sort_by_key(|&(s, k)| (Reverse(s), k));
        let want = ((self.params.size_m / 3_000) * self.settings.rain as i64 / 100).clamp(1, 36) as usize;
        let mut chosen: Vec<(i64, i64)> = Vec::new();
        let mut rng = Rng::new(seed);
        for &(_, k) in &cands {
            if chosen.len() >= want {
                break;
            }
            let (x, y) = self.sample_m(k % n, k / n);
            if chosen.iter().any(|&(a, b)| (a - x).pow(2) + (b - y).pow(2) < 2_600i64.pow(2)) {
                continue;
            }
            chosen.push((x, y));
            let r = 230 + rng.below(320) as i64;
            let depth = 900 + rng.below(900) as i64;
            let reach = r * 14 / 10;
            let (i0, j0) = (((x - reach) / sp).max(0) as usize, ((y - reach) / sp).max(0) as usize);
            let (i1, j1) = (((x + reach) / sp).min(n as i64 - 1) as usize, ((y + reach) / sp).min(n as i64 - 1) as usize);
            for jj in j0..=j1 {
                for ii in i0..=i1 {
                    let (px, py) = self.sample_m(ii, jj);
                    // A lobed shoreline: the radius wanders with the angle.
                    let wob = 1_000 + value_noise(seed ^ 3, px, py, 260) * 300 / 32_768;
                    let rr = r * wob / 1_000;
                    let d2 = (px - x).pow(2) + (py - y).pow(2);
                    if d2 >= rr * rr {
                        continue;
                    }
                    let t = d2 * 1_000 / (rr * rr); // 0 at the centre
                    let kk = self.idx(ii, jj);
                    if self.height_cm[kk] > 0 {
                        let cut = depth * (1_000 - t) / 1_000;
                        self.height_cm[kk] = (self.height_cm[kk] as i64 - cut).max(50) as i32;
                    }
                }
            }
        }
    }

    /// Filled depressions deeper than a metre and larger than a few hectares.
    fn find_lakes(&mut self, filled: &[i64]) {
        let n = self.n;
        let deep = |k: usize| self.height_cm[k] > -50 && filled[k] - self.height_cm[k] as i64 >= LAKE_DEPTH_CM;
        let mut seen = vec![false; n * n];
        let mut lakes = Vec::new();
        let mut ids = vec![0u16; n * n];
        for k0 in 0..n * n {
            if seen[k0] || !deep(k0) {
                continue;
            }
            let mut comp = vec![k0];
            seen[k0] = true;
            let mut q = 0;
            while q < comp.len() {
                let k = comp[q];
                q += 1;
                for (a, b) in self.neighbours(k % n, k / n) {
                    let kk = self.idx(a, b);
                    if !seen[kk] && deep(kk) {
                        seen[kk] = true;
                        comp.push(kk);
                    }
                }
            }
            if comp.len() < LAKE_MIN_CELLS || lakes.len() >= u16::MAX as usize - 1 {
                continue;
            }
            let level = comp.iter().map(|&k| filled[k]).max().unwrap_or(0);
            let (sx, sy) = comp.iter().fold((0i64, 0i64), |(sx, sy), &k| {
                let (x, y) = self.sample_m(k % n, k / n);
                (sx + x, sy + y)
            });
            let c = comp.len() as i64;
            lakes.push(Lake { level_cm: level as i32, cx: (sx / c) as i32, cy: (sy / c) as i32, cells: comp.len() as u32 });
            let id = lakes.len() as u16;
            for &k in &comp {
                ids[k] = id;
            }
        }
        self.lakes = lakes;
        self.lake_id = ids;
    }

    /// River centre lines from the D8 graph, then meandered and smoothed.
    fn trace_rivers(&mut self, r: &Routing) {
        let n = self.n;
        let is_river = |k: usize| r.flow[k] >= BROOK_FLOW && self.height_cm[k] > 0 && self.lake_id[k] == 0;
        let mut has_up = vec![false; n * n];
        for k in 0..n * n {
            if is_river(k) && r.down[k] != usize::MAX && is_river(r.down[k]) {
                has_up[r.down[k]] = true;
            }
        }
        // Lake outlets start rivers too: a river cell fed only by a lake.
        let mut sources: Vec<usize> = (0..n * n).filter(|&k| is_river(k) && !has_up[k]).collect();
        // Highest sources first, so the longest stems claim the main channel.
        sources.sort_by_key(|&k| (Reverse(r.filled[k]), k));
        let mut visited = vec![false; n * n];
        let seed = stream_seed(self.params.seed, Stream::WorldDetail, 21);
        let mut rivers = Vec::new();
        for (rid, &src) in sources.iter().enumerate() {
            let mut cells = Vec::new();
            let mut cur = src;
            loop {
                cells.push(cur);
                visited[cur] = true;
                let nxt = r.down[cur];
                if nxt == usize::MAX {
                    break;
                }
                if !is_river(nxt) || visited[nxt] {
                    cells.push(nxt); // the mouth: sea, lake or a larger river
                    break;
                }
                cur = nxt;
            }
            if cells.len() < 3 {
                continue;
            }
            // Water level falls monotonically from the source.
            let mut pts: Vec<RiverPt> = Vec::with_capacity(cells.len());
            let mut level = i64::MAX;
            for &k in &cells {
                let (x, y) = self.sample_m(k % n, k / n);
                let h = self.height_cm[k] as i64;
                let lake = self.lake_id[k];
                level = if lake > 0 {
                    level.min(self.lakes[lake as usize - 1].level_cm as i64)
                } else if h < 0 {
                    0
                } else {
                    level.min(h - 60)
                }
                .max(0);
                let w = channel_width(r.flow[k]);
                pts.push(RiverPt { x: x as i32, y: y as i32, w: w as u16, level_cm: level as i32 });
            }
            // A torrent is narrow: where the water falls steeply the channel
            // cuts down rather than spreading, whatever its catchment.
            let lv: Vec<i64> = pts.iter().map(|p| p.level_cm as i64).collect();
            for i in 0..pts.len() {
                let (a, b) = (i.saturating_sub(4), (i + 4).min(pts.len() - 1));
                let run_m = isqrt(((pts[b].x - pts[a].x) as i64).pow(2) + ((pts[b].y - pts[a].y) as i64).pow(2)).max(1);
                let permille = (lv[a] - lv[b]) * 10 / run_m;
                let w = pts[i].w as i64 * 12 / (12 + (permille - 8).max(0));
                pts[i].w = w.max(4) as u16;
            }
            let pts = meander(&pts, seed ^ rid as u64, |x, y| self.height_cm[self.cell_of(x, y)] as i64);
            rivers.push(River { pts });
        }
        self.rivers = rivers;
    }

    /// Paint channel cells and carve the bed; lower the banks into a flood plain.
    fn paint_rivers(&mut self) {
        let n = self.n as i64;
        let sp = self.params.spacing_m;
        for ri in 0..self.rivers.len() {
            let pts = std::mem::take(&mut self.rivers[ri].pts);
            for s in pts.windows(2) {
                let (a, b) = (s[0], s[1]);
                let half = (a.w.max(b.w) as i64 / 2).max(9);
                let reach = half + sp + 8;
                let (x0, x1) = ((a.x.min(b.x) as i64 - reach) / sp, (a.x.max(b.x) as i64 + reach) / sp + 1);
                let (y0, y1) = ((a.y.min(b.y) as i64 - reach) / sp, (a.y.max(b.y) as i64 + reach) / sp + 1);
                for j in y0.max(0)..=y1.min(n - 1) {
                    for i in x0.max(0)..=x1.min(n - 1) {
                        let p = (i * sp, j * sp);
                        let (d2, t) = seg_dist2(p, (a.x as i64, a.y as i64), (b.x as i64, b.y as i64));
                        let w = (a.w as i64 * (1024 - t) + b.w as i64 * t) / 1024;
                        let level = (a.level_cm as i64 * (1024 - t) + b.level_cm as i64 * t) / 1024;
                        let k = (j * n + i) as usize;
                        if self.height_cm[k] < 0 || self.lake_id[k] > 0 {
                            continue;
                        }
                        let hw = (w / 2).max(9);
                        if d2 <= hw * hw {
                            let depth = (90 + w * 5).min(520);
                            self.height_cm[k] = (self.height_cm[k] as i64).min(level - depth).max(-80) as i32;
                            self.river_w[k] = self.river_w[k].max(w.min(255) as u8);
                        } else if d2 <= (hw + sp + 8).pow(2) {
                            // The bank: a low flood plain a little above the water.
                            let bank = level + 70 + w * 2;
                            self.height_cm[k] = (self.height_cm[k] as i64).min(bank) as i32;
                        }
                    }
                }
            }
            self.rivers[ri].pts = pts;
        }
    }

    /// Wetness: catchment, flatness and nearness to water.
    fn wetness(&mut self) {
        let n = self.n;
        let mut near = vec![0u8; n * n];
        for j in 0..n {
            for i in 0..n {
                let k = self.idx(i, j);
                if self.river_w[k] > 0 || self.lake_id[k] > 0 {
                    for dj in -5i64..=5 {
                        for di in -5i64..=5 {
                            let (a, b) = (i as i64 + di, j as i64 + dj);
                            if a < 0 || b < 0 || a >= n as i64 || b >= n as i64 {
                                continue;
                            }
                            let v = (100 - (di.abs().max(dj.abs())) * 16) as u8;
                            let kk = b as usize * n + a as usize;
                            near[kk] = near[kk].max(v);
                        }
                    }
                }
            }
        }
        for j in 0..n {
            for i in 0..n {
                let k = self.idx(i, j);
                let slope = self.slope_permille(i, j);
                let h = self.height_cm[k] as i64;
                let catch = (isqrt(self.flow[k] as i64) * 3).min(110);
                let flat = (90 - slope / 2).max(0);
                let low = ((12_000 - h) / 200).clamp(0, 40);
                let rain = (self.rain_mm.get(k).copied().unwrap_or(850) as i64 - crate::climate::BASE_RAIN_MM) / 25;
                self.wet[k] = (catch + flat + low + near[k] as i64 - 40 + rain.clamp(-45, 60)).clamp(0, 255) as u8;
            }
        }
    }
}

/// Resample a D8 cell path every ~3 cells, swing it into meanders where the
/// land is flat, then Chaikin-smooth it twice. Integer maths throughout.
fn meander(pts: &[RiverPt], seed: u64, height: impl Fn(i64, i64) -> i64) -> Vec<RiverPt> {
    let last = pts.len() - 1;
    let mut thin: Vec<RiverPt> = pts.iter().enumerate().filter(|(i, _)| i % 2 == 0 || *i == last).map(|(_, p)| *p).collect();
    if thin.len() < 3 {
        return pts.to_vec();
    }
    // Arc length along the line drives the noise, so a river swings smoothly.
    let mut arc = 0i64;
    let mut out = Vec::with_capacity(thin.len());
    out.push(thin[0]);
    for i in 1..thin.len() - 1 {
        let (p, a, b) = (thin[i], thin[i - 1], thin[i + 1]);
        arc += isqrt(((p.x - a.x) as i64).pow(2) + ((p.y - a.y) as i64).pow(2));
        let (tx, ty) = ((b.x - a.x) as i64, (b.y - a.y) as i64);
        let tl = isqrt(tx * tx + ty * ty).max(1);
        let drop = (a.level_cm - b.level_cm) as i64; // cm over ~2 steps
        let _ = &height;
        let lowland = ((450 - drop) * 1_000 / 450).clamp(150, 1_000);
        let amp = (p.w as i64 * 5 / 2 + 30).min(220) * lowland / 1_000;
        // Ease in from the source and out at the mouth so joins stay joined.
        let ease = (i as i64).min((thin.len() - 1 - i) as i64).min(4) * 250;
        // Loops about twelve widths long, their phase and size wandering.
        let wl = (p.w as i64 * 12).max(160);
        let phase = arc * 4_096 / wl + value_noise(seed, arc, 0, wl * 3) / 16;
        let size = 700 + value_noise(seed ^ 1, arc, 0, wl * 2).abs() * 600 / 32_768;
        let off = isin(phase) * amp / 1_024 * size / 1_000 * ease / 1_000;
        out.push(RiverPt { x: p.x - (ty * off / tl) as i32, y: p.y + (tx * off / tl) as i32, ..p });
    }
    out.push(*thin.last().unwrap());
    thin = out;
    for _ in 0..2 {
        let mut s = Vec::with_capacity(thin.len() * 2);
        s.push(thin[0]);
        for w in thin.windows(2) {
            let (a, b) = (w[0], w[1]);
            let lerp = |u: i64, v: i64, t: i64| (u * (4 - t) + v * t) / 4;
            for t in [1, 3] {
                s.push(RiverPt {
                    x: lerp(a.x as i64, b.x as i64, t) as i32,
                    y: lerp(a.y as i64, b.y as i64, t) as i32,
                    w: lerp(a.w as i64, b.w as i64, t) as u16,
                    level_cm: lerp(a.level_cm as i64, b.level_cm as i64, t) as i32,
                });
            }
        }
        s.push(*thin.last().unwrap());
        thin = s;
    }
    thin
}

/// Sine on a 4096-step circle, ±1024 (Bhaskara-style parabola).
fn isin(phase: i64) -> i64 {
    let p = phase.rem_euclid(4_096);
    let (half, sign) = if p < 2_048 { (p, 1) } else { (p - 2_048, -1) };
    // 4x(1-x) on the half period, with x in 0..2048.
    sign * 4 * half * (2_048 - half) / 2_048 / 2
}
