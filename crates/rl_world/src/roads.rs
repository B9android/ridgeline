//! Roads between settlements, with bridges where they cross water.

use crate::{Bridge, Ford, Ground, World, isqrt, unit1024};
use rl_core::V2;
use std::cmp::Reverse;
use std::collections::BinaryHeap;

impl World {
    /// A* on a coarse grid between settlements joined by a minimum spanning
    /// tree plus short extra links. Links between towns are highways.
    pub(crate) fn build_roads(&mut self) {
        let m = self.settlements.len();
        if m < 2 {
            return;
        }
        let pos: Vec<(i64, i64)> = self.settlements.iter().map(|s| (s.pos.x.to_num(), s.pos.y.to_num())).collect();
        let rank: Vec<u8> = self.settlements.iter().map(|s| s.rank).collect();
        let d2 = |a: usize, b: usize| (pos[a].0 - pos[b].0).pow(2) + (pos[a].1 - pos[b].1).pow(2);
        let mut in_tree = vec![false; m];
        in_tree[0] = true;
        let mut edges = Vec::new();
        for _ in 1..m {
            let mut best = (i64::MAX, 0, 0);
            for a in 0..m {
                if !in_tree[a] {
                    continue;
                }
                for (b, &done) in in_tree.iter().enumerate() {
                    if !done && d2(a, b) < best.0 {
                        best = (d2(a, b), a, b);
                    }
                }
            }
            in_tree[best.2] = true;
            edges.push((best.1, best.2));
        }
        // history: the roads trade laid over the centuries, between places
        // that still stand; turnpikes between towns where the roads are good.
        let site_of: Vec<u32> = self.settlements.iter().map(|s| s.site).collect();
        let roads = self.settings.roads as i64;
        let mut traffic: Vec<((usize, usize), i64)> = Vec::new();
        for r in &self.history.routes {
            let (Some(a), Some(b)) = (site_of.iter().position(|&s| s == r.a), site_of.iter().position(|&s| s == r.b)) else { continue };
            let (a, b) = (a.min(b), a.max(b));
            traffic.push(((a, b), r.traffic));
            if !edges.contains(&(a, b)) && !edges.contains(&(b, a)) {
                edges.push((a, b));
            }
        }
        let turnpike: i64 = 6_500 * roads / 100;
        for a in 0..m {
            for b in a + 1..m {
                if rank[a] == 0 && rank[b] == 0 && roads >= 100 && d2(a, b) < turnpike * turnpike && !edges.contains(&(a, b)) && !edges.contains(&(b, a)) {
                    edges.push((a, b));
                }
            }
        }
        // The busiest routes are highways too, if the island builds them.
        let mut busy: Vec<i64> = traffic.iter().map(|t| t.1).collect();
        busy.sort_unstable();
        let busy_cut = busy.get(busy.len().saturating_sub(1 + busy.len() * (roads.clamp(40, 200) as usize) / 1_000)).copied().unwrap_or(i64::MAX);
        let highway = |a: usize, b: usize| -> bool {
            if roads < 60 {
                return false;
            }
            let t = traffic.iter().find(|t| t.0 == (a.min(b), a.max(b))).map_or(0, |t| t.1);
            (rank[a] == 0 && rank[b] == 0) || (roads >= 100 && t >= busy_cut && rank[a].min(rank[b]) == 0)
        };
        // Highways first, so lesser roads join them rather than run beside them.
        edges.sort_by_key(|&(a, b)| (!highway(a, b), rank[a].max(rank[b]), d2(a, b), a, b));
        let c = (64 / self.params.spacing_m).max(1) as usize; // coarse step in samples
        for (a, b) in edges {
            let class = if highway(a, b) { 3 } else { 2 };
            if let Some(path) = self.astar(pos[a], pos[b], c) {
                self.paint_path(&path, class);
                self.roads.push(path.iter().map(|&(x, y)| V2::from_int(x, y)).collect());
                self.road_kind.push(class);
                self.road_ends.push((a as u16, b as u16));
            }
        }
        self.old_ways(c);
        self.old_way_count = self.tracks.len();
    }

    /// Tracks to the castles, abbeys and ruins history left, and the old
    /// roads to places that died: field paths, not the march graph.
    fn old_ways(&mut self, c: usize) {
        use crate::history::{SiteKind, SiteState};
        let towns: Vec<(i64, i64)> = self.settlements.iter().map(|s| (s.pos.x.to_num(), s.pos.y.to_num())).collect();
        if towns.is_empty() {
            return;
        }
        let mut links: Vec<((i64, i64), (i64, i64))> = Vec::new();
        for s in &self.history.sites {
            if s.settlement.is_some() {
                continue;
            }
            // Ruined hamlets that never were more than a few houses leave no road.
            if s.kind == SiteKind::Settlement && s.state == SiteState::Ruined && s.peak_pop < 150 {
                continue;
            }
            let p = (s.x as i64, s.y as i64);
            let near = towns.iter().copied().min_by_key(|&t| (t.0 - p.0).pow(2) + (t.1 - p.1).pow(2)).unwrap();
            if (near.0 - p.0).pow(2) + (near.1 - p.1).pow(2) < 5_000i64.pow(2) {
                links.push((near, p));
            }
        }
        for (a, b) in links {
            if let Some(path) = self.astar(a, b, c) {
                self.paint_path(&path, 1);
                self.tracks.push(path.iter().map(|&(x, y)| V2::from_int(x, y)).collect());
            }
        }
    }

    pub(crate) fn astar(&self, from: (i64, i64), to: (i64, i64), c: usize) -> Option<Vec<(i64, i64)>> {
        let sp = self.params.spacing_m;
        let gn = (self.n - 1) / c + 1;
        let cell = |p: (i64, i64)| ((p.0 / sp) as usize / c, (p.1 / sp) as usize / c);
        let (si, sj) = cell(from);
        let (ti, tj) = cell(to);
        let cost_of = |gi: usize, gj: usize| -> Option<i64> {
            let k = self.idx((gi * c).min(self.n - 1), (gj * c).min(self.n - 1));
            if self.road_class[k] >= 2 {
                return Some(55); // follow an existing road
            }
            match self.ground[k] {
                Ground::Sea | Ground::Lake => None,
                // Bridges are dear: cross where the river is narrow.
                Ground::River => Some(1_400 + self.river_w[k] as i64 * 160),
                Ground::Bridge => Some(60),
                Ground::Marsh | Ground::Swamp => Some(650),
                Ground::Rock => Some(1_100),
                Ground::Alpine => Some(500),
                Ground::Forest => Some(160),
                Ground::Heath => Some(120),
                Ground::Town => Some(80),
                _ => Some(100),
            }
        };
        let h = |gi: usize, gj: usize| self.height_cm[self.idx((gi * c).min(self.n - 1), (gj * c).min(self.n - 1))] as i64;
        let heur = |gi: usize, gj: usize| ((gi as i64 - ti as i64).abs() + (gj as i64 - tj as i64).abs()) * 55;
        let mut g = vec![i64::MAX; gn * gn];
        let mut prev = vec![usize::MAX; gn * gn];
        let mut open = BinaryHeap::new();
        g[sj * gn + si] = 0;
        open.push(Reverse((heur(si, sj), sj * gn + si)));
        while let Some(Reverse((f, k))) = open.pop() {
            let (ci, cj) = (k % gn, k / gn);
            if f > g[k].saturating_add(heur(ci, cj)) {
                continue; // stale entry
            }
            if (ci, cj) == (ti, tj) {
                let mut out = vec![];
                let mut cur = k;
                while cur != usize::MAX {
                    let (a, b) = (cur % gn, cur / gn);
                    out.push(((a * c) as i64 * sp, (b * c) as i64 * sp));
                    cur = prev[cur];
                }
                out.reverse();
                return Some(out);
            }
            for (dx, dy) in [(-1i64, 0i64), (1, 0), (0, -1), (0, 1), (-1, -1), (1, -1), (-1, 1), (1, 1)] {
                let ni = ci as i64 + dx;
                let nj = cj as i64 + dy;
                if ni < 0 || nj < 0 || ni >= gn as i64 || nj >= gn as i64 {
                    continue;
                }
                let (ni, nj) = (ni as usize, nj as usize);
                let Some(base) = cost_of(ni, nj) else { continue };
                let climb = (h(ni, nj) - h(ci, cj)).abs();
                let diag = if dx != 0 && dy != 0 { 141 } else { 100 };
                let step = base * diag / 100 + climb * climb / 400;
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

    /// Paint a road of `class` along a path. Water it crosses becomes a
    /// bridge (roads and highways) or a ford (tracks over small streams;
    /// wider water gets a timber bridge even on a track).
    pub(crate) fn paint_path(&mut self, path: &[(i64, i64)], class: u8) {
        let sp = self.params.spacing_m;
        // Walk the path at sample spacing, collecting each wet run.
        let mut run: Vec<usize> = Vec::new();
        let mut run_ends: Option<((i64, i64), (i64, i64))> = None;
        let mut last = None;
        for w in path.windows(2) {
            let (a, b) = (w[0], w[1]);
            let steps = (((b.0 - a.0).abs().max((b.1 - a.1).abs())) / sp).max(1);
            for s in 0..=steps {
                let x = a.0 + (b.0 - a.0) * s / steps;
                let y = a.1 + (b.1 - a.1) * s / steps;
                let k = self.cell_of(x, y);
                if last == Some(k) {
                    continue;
                }
                last = Some(k);
                let g = self.ground[k];
                if g == Ground::River {
                    run.push(k);
                    run_ends = Some(match run_ends {
                        None => ((x, y), (x, y)),
                        Some((s0, _)) => (s0, (x, y)),
                    });
                    continue;
                }
                if !run.is_empty() {
                    self.finish_crossing(&run, run_ends.take().unwrap(), class);
                    run.clear();
                }
                if g == Ground::Sea || g == Ground::Lake {
                    continue;
                }
                self.road_class[k] = self.road_class[k].max(class);
                if !matches!(g, Ground::Bridge | Ground::Ford | Ground::Town) {
                    self.ground[k] = Ground::Road;
                }
            }
        }
        if !run.is_empty() {
            self.finish_crossing(&run, run_ends.take().unwrap(), class);
        }
    }

    fn finish_crossing(&mut self, run: &[usize], ends: ((i64, i64), (i64, i64)), class: u8) {
        let widest = run.iter().map(|&k| self.river_w[k]).max().unwrap_or(0) as i64;
        let ((x0, y0), (x1, y1)) = ends;
        let (dx, dy) = unit1024(x1 - x0, y1 - y0);
        let len = isqrt((x1 - x0).pow(2) + (y1 - y0).pow(2)) + self.params.spacing_m * 2;
        let (cx, cy) = ((x0 + x1) / 2, (y0 + y1) / 2);
        if class == 1 && widest <= 22 {
            for &k in run {
                self.ground[k] = Ground::Ford;
                self.road_class[k] = self.road_class[k].max(1);
            }
            self.fords.push(Ford { x: cx as i32, y: cy as i32, dx: dx as i32, dy: dy as i32, len_m: len as i32 });
            return;
        }
        // Deck a little above the higher bank.
        let bank = |x: i64, y: i64| {
            let k = self.cell_of(x - dx * self.params.spacing_m / 1024, y - dy * self.params.spacing_m / 1024);
            self.height_cm[k] as i64
        };
        let deck = bank(x0, y0).max(bank(x1 + dx * self.params.spacing_m * 2 / 1024, y1 + dy * self.params.spacing_m * 2 / 1024)).max(150) + 60;
        // On a falling river one bank can lie below the water upstream:
        // keep the deck clear of the water under its middle.
        let deck = deck.max(self.river_level_near(cx, cy) as i64 + 250);
        for &k in run {
            self.ground[k] = Ground::Bridge;
            self.road_class[k] = self.road_class[k].max(class);
        }
        self.bridges.push(Bridge {
            x: cx as i32,
            y: cy as i32,
            dx: dx as i32,
            dy: dy as i32,
            len_m: len as i32,
            width_m: if class >= 3 { 9 } else if class == 2 { 7 } else { 4 },
            stone: class >= 3 || widest >= 30,
            deck_cm: deck as i32,
        });
    }

    /// Shallow, gravelly stretches of the middling rivers that men can wade,
    /// a couple of kilometres apart and away from the bridges.
    pub(crate) fn natural_fords(&mut self) {
        let sp = self.params.spacing_m;
        let mut new = Vec::new();
        for r in &self.rivers {
            let mut since = 900i64; // the first ford comes sooner
            for w in r.pts.windows(3) {
                let (a, p, b) = (w[0], w[1], w[2]);
                since += isqrt(((p.x - a.x) as i64).pow(2) + ((p.y - a.y) as i64).pow(2));
                if since < 1_800 || !(12..=44).contains(&p.w) || (a.level_cm - b.level_cm) > 60 {
                    continue;
                }
                let (px, py) = (p.x as i64, p.y as i64);
                let near_crossing = self.bridges.iter().any(|q| (q.x as i64 - px).pow(2) + (q.y as i64 - py).pow(2) < 700i64.pow(2))
                    || new.iter().chain(self.fords.iter()).any(|q: &Ford| (q.x as i64 - px).pow(2) + (q.y as i64 - py).pow(2) < 900i64.pow(2));
                if near_crossing {
                    continue;
                }
                since = 0;
                let (tx, ty) = unit1024((b.x - a.x) as i64, (b.y - a.y) as i64);
                new.push(Ford { x: p.x, y: p.y, dx: -ty as i32, dy: tx as i32, len_m: p.w as i32 + sp as i32 * 2 });
            }
        }
        for f in &new {
            let reach = f.len_m as i64 / 2 + sp;
            let (fx, fy) = (f.x as i64, f.y as i64);
            let n = self.n as i64;
            let lvl = self.river_level_near(fx, fy);
            for j in ((fy - reach) / sp).max(0)..=((fy + reach) / sp).min(n - 1) {
                for i in ((fx - reach) / sp).max(0)..=((fx + reach) / sp).min(n - 1) {
                    let k = self.idx(i as usize, j as usize);
                    if self.ground[k] == Ground::River && (i * sp - fx).pow(2) + (j * sp - fy).pow(2) <= reach * reach {
                        self.ground[k] = Ground::Ford;
                        // A ford is a shallow bar: raise the bed to just under the water.
                        self.height_cm[k] = self.height_cm[k].max(lvl - 45);
                    }
                }
            }
        }
        self.fords.extend(new);
    }

    /// Water level of the nearest river point, centimetres.
    pub fn river_level_near(&self, x: i64, y: i64) -> i32 {
        let mut best = (i64::MAX, 0);
        for r in &self.rivers {
            for p in &r.pts {
                let d = (p.x as i64 - x).pow(2) + (p.y as i64 - y).pow(2);
                if d < best.0 {
                    best = (d, p.level_cm);
                }
            }
        }
        best.1
    }
}
