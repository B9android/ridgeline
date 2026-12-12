//! Harbours and sea lanes, ready for ships: every coastal settlement gets a
//! quay or a cove where boats tie up, a pier out to water deep enough for
//! its craft, and the harbours are joined by lanes over water deep enough to
//! sail, with one lane out to the open sea from the capital. The sim does
//! not move ships yet; these are the places and paths it will use.

use crate::{Ground, World, isqrt, unit1024};
use rl_core::V2;
use std::cmp::Reverse;
use std::collections::BinaryHeap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum HarbourKind {
    /// The capital's or a town's harbour: a stone quay for sea-going ships.
    Port,
    /// A village quay for coasters and fishing boats.
    Quay,
    /// A hamlet's cove: boats drawn up on the shingle, a timber jetty.
    Cove,
}

#[derive(Clone, Copy, Debug)]
pub struct Harbour {
    /// Head of the pier, in the water, metres.
    pub x: i32,
    pub y: i32,
    /// Root of the pier on the shore, metres.
    pub sx: i32,
    pub sy: i32,
    /// Seaward, unit × 1024.
    pub dx: i32,
    pub dy: i32,
    /// Water at the pier head, centimetres.
    pub depth_cm: i32,
    pub kind: HarbourKind,
    pub settlement: u16,
    /// Boats that can lie alongside.
    pub berths: u8,
}

impl Harbour {
    /// Deepest draught that can lie at the pier head, centimetres.
    pub fn draught_cm(&self) -> i32 {
        (self.depth_cm - 50).max(0)
    }
}

/// Least depth for a lane, centimetres: a laden brig draws about 3 m.
pub const LANE_DEPTH_CM: i64 = 300;

impl World {
    pub(crate) fn find_harbours(&mut self) {
        let sp = self.params.spacing_m;
        let mut out = Vec::new();
        for (si, s) in self.settlements.iter().enumerate() {
            if !s.port {
                continue;
            }
            let (cx, cy): (i64, i64) = (s.pos.x.to_num(), s.pos.y.to_num());
            let kind = if s.rank == 0 { HarbourKind::Port } else if s.rank == 1 { HarbourKind::Quay } else { HarbourKind::Cove };
            let want = match kind {
                HarbourKind::Port => 450,
                HarbourKind::Quay => 250,
                HarbourKind::Cove => 120,
            };
            // Shore cells (dry land with sea beside) within reach of the town.
            let reach = 700;
            let mut best: Option<(i64, i64, i64)> = None;
            let (i0, i1) = (((cx - reach) / sp).max(1), ((cx + reach) / sp).min(self.n as i64 - 2));
            let (j0, j1) = (((cy - reach) / sp).max(1), ((cy + reach) / sp).min(self.n as i64 - 2));
            for j in j0..=j1 {
                for i in i0..=i1 {
                    let k = self.idx(i as usize, j as usize);
                    if self.height_cm[k] <= 0 || self.ground[k].is_water() {
                        continue;
                    }
                    let sea_next = self.neighbours(i as usize, j as usize).any(|(a, b)| self.ground[self.idx(a, b)] == Ground::Sea);
                    if !sea_next {
                        continue;
                    }
                    let (x, y) = (i * sp, j * sp);
                    let d = isqrt((x - cx).pow(2) + (y - cy).pow(2));
                    // Deep water close in is worth a walk.
                    let deep = self.sea_depth_cm(x + 0, y) + self.depth_around(x, y, 64);
                    let score = deep / 4 - d;
                    if best.is_none_or(|b| score > b.0) {
                        best = Some((score, x, y));
                    }
                }
            }
            let Some((_, sx, sy)) = best else { continue };
            // Seaward: towards the sea cells around the root.
            let (mut ax, mut ay) = (0i64, 0i64);
            for dj in -4i64..=4 {
                for di in -4i64..=4 {
                    let (x, y) = (sx + di * sp, sy + dj * sp);
                    if self.ground_at_m(x, y) == Ground::Sea {
                        ax += di;
                        ay += dj;
                    }
                }
            }
            let (dx, dy) = unit1024(ax, ay);
            // Run the pier out until the water is deep enough (or 140 m).
            let mut len = 8;
            while len < 140 && self.sea_depth_cm(sx + dx * len / 1024, sy + dy * len / 1024) < want {
                len += 4;
            }
            let (x, y) = (sx + dx * len / 1024, sy + dy * len / 1024);
            let depth = self.sea_depth_cm(x, y);
            if depth < 60 {
                continue;
            }
            let berths = match kind {
                HarbourKind::Port => 8,
                HarbourKind::Quay => 4,
                HarbourKind::Cove => 2,
            };
            out.push(Harbour { x: x as i32, y: y as i32, sx: sx as i32, sy: sy as i32, dx: dx as i32, dy: dy as i32, depth_cm: depth as i32, kind, settlement: si as u16, berths });
        }
        self.harbours = out;
    }

    fn depth_around(&self, x: i64, y: i64, r: i64) -> i64 {
        let mut best = 0;
        for (dx, dy) in [(r, 0), (-r, 0), (0, r), (0, -r)] {
            best = best.max(self.sea_depth_cm(x + dx, y + dy));
        }
        best
    }

    /// Depth of the sea at a point in centimetres (0 on land, lakes and rivers).
    pub fn sea_depth_cm(&self, x: i64, y: i64) -> i64 {
        let s = self.params.size_m;
        if x < 0 || y < 0 || x > s || y > s {
            return 2_000;
        }
        let k = self.cell_of(x, y);
        if self.ground[k] != Ground::Sea {
            return 0;
        }
        (-self.height_cm_at(x * 100, y * 100)).max(0)
    }

    /// Can a hull drawing `draught_cm` float here?
    pub fn navigable(&self, p: V2, draught_cm: i64) -> bool {
        self.sea_depth_cm(p.x.to_num(), p.y.to_num()) > draught_cm + 30
    }

    /// Lanes between neighbouring harbours and out to sea from the first
    /// (the capital's, when it is a port).
    pub(crate) fn sea_lanes(&mut self) {
        let hs = self.harbours.clone();
        if hs.is_empty() {
            return;
        }
        let mut lanes = Vec::new();
        let c = 64i64;
        // Join each harbour to its nearest neighbour or two by water.
        let mut pairs: Vec<(usize, usize)> = Vec::new();
        for (a, ha) in hs.iter().enumerate() {
            let mut near: Vec<(i64, usize)> = hs
                .iter()
                .enumerate()
                .filter(|&(b, _)| b != a)
                .map(|(b, hb)| (((ha.x - hb.x) as i64).pow(2) + ((ha.y - hb.y) as i64).pow(2), b))
                .collect();
            near.sort();
            for &(_, b) in near.iter().take(2) {
                let p = (a.min(b), a.max(b));
                if !pairs.contains(&p) {
                    pairs.push(p);
                }
            }
        }
        for (a, b) in pairs {
            if let Some(path) = self.sail((hs[a].x as i64, hs[a].y as i64), (hs[b].x as i64, hs[b].y as i64), c) {
                lanes.push(path);
            }
        }
        // Out to the open sea: the nearest map edge from the main port.
        let main = hs.iter().find(|h| h.kind == HarbourKind::Port).unwrap_or(&hs[0]);
        let s = self.params.size_m;
        let (mx, my) = (main.x as i64, main.y as i64);
        let edge = [(mx, 32), (mx, s - 32), (32, my), (s - 32, my)].into_iter().min_by_key(|&(x, y)| (x - mx).pow(2) + (y - my).pow(2)).unwrap();
        if let Some(path) = self.sail((mx, my), edge, c) {
            lanes.push(path);
        }
        self.sea_lanes = lanes;
    }

    /// A* over water deep enough to sail, on a `c`-metre grid. The ends may
    /// lie in shallows (a pier head): the first and last cells are free.
    fn sail(&self, from: (i64, i64), to: (i64, i64), c: i64) -> Option<Vec<V2>> {
        let s = self.params.size_m;
        let gn = (s / c + 1) as usize;
        let cell = |p: (i64, i64)| ((p.0 / c).clamp(0, gn as i64 - 1) as usize, (p.1 / c).clamp(0, gn as i64 - 1) as usize);
        let (si, sj) = cell(from);
        let (ti, tj) = cell(to);
        let near_end = |i: usize, j: usize| (i as i64 - si as i64).abs().max((j as i64 - sj as i64).abs()) <= 2 || (i as i64 - ti as i64).abs().max((j as i64 - tj as i64).abs()) <= 2;
        let cost = |i: usize, j: usize| -> Option<i64> {
            let d = self.sea_depth_cm(i as i64 * c, j as i64 * c);
            if d < LANE_DEPTH_CM && !(near_end(i, j) && d > 0) {
                return None;
            }
            // Keep off the shoals: shallow water costs more.
            Some(100 + (1_200 - d).max(0) / 8)
        };
        let heur = |i: usize, j: usize| ((i as i64 - ti as i64).abs() + (j as i64 - tj as i64).abs()) * 100;
        let mut g = vec![i64::MAX; gn * gn];
        let mut prev = vec![usize::MAX; gn * gn];
        let mut open = BinaryHeap::new();
        g[sj * gn + si] = 0;
        open.push(Reverse((heur(si, sj), sj * gn + si)));
        while let Some(Reverse((f, k))) = open.pop() {
            let (ci, cj) = (k % gn, k / gn);
            if f > g[k].saturating_add(heur(ci, cj)) {
                continue;
            }
            if (ci, cj) == (ti, tj) {
                let mut out = vec![V2::from_int(to.0, to.1)];
                let mut cur = prev[k];
                while cur != usize::MAX && prev[cur] != usize::MAX {
                    out.push(V2::from_int((cur % gn) as i64 * c, (cur / gn) as i64 * c));
                    cur = prev[cur];
                }
                out.push(V2::from_int(from.0, from.1));
                out.reverse();
                return Some(out);
            }
            for (dx, dy) in [(-1i64, 0i64), (1, 0), (0, -1), (0, 1), (-1, -1), (1, -1), (-1, 1), (1, 1)] {
                let (ni, nj) = (ci as i64 + dx, cj as i64 + dy);
                if ni < 0 || nj < 0 || ni >= gn as i64 || nj >= gn as i64 {
                    continue;
                }
                let (ni, nj) = (ni as usize, nj as usize);
                let Some(step) = cost(ni, nj) else { continue };
                let step = step * if dx != 0 && dy != 0 { 141 } else { 100 } / 100;
                let nk = nj * gn + ni;
                let ng = g[k].saturating_add(step);
                if ng < g[nk] {
                    g[nk] = ng;
                    prev[nk] = k;
                    open.push(Reverse((ng + heur(ni, nj), nk)));
                }
            }
        }
        None
    }
}
