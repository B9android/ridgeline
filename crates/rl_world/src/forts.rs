//! Permanent fortifications: the capital's wall and citadel, and earth
//! redoubts on the heights over the main river bridges.

use crate::{Fort, FortKind, Ground, World};

/// Half the thickness of a rampart ring, metres.
pub(crate) const RAMPART_HALF_M: i64 = 10;

impl World {
    pub(crate) fn place_forts(&mut self) {
        let sp = self.params.spacing_m;
        // The capital: a bastioned wall round the core and a citadel on the
        // best height near it.
        if let Some(ci) = self.settlements.iter().position(|s| s.city) {
            let s = &self.settlements[ci];
            let (cx, cy): (i64, i64) = (s.pos.x.to_num(), s.pos.y.to_num());
            let wall_r = s.core_m + 30;
            self.forts.push(Fort { x: cx as i32, y: cy as i32, r_m: wall_r as i32, kind: FortKind::TownWall, settlement: Some(ci as u16) });
            let mut best: Option<(i64, i64, i64)> = None;
            for ring in [470i64, 560, 650] {
                for a in 0..24i64 {
                    let (dx, dy) = DIRS24[a as usize];
                    let (x, y) = (cx + dx * ring / 1024, cy + dy * ring / 1024);
                    if !self.fort_site_ok(x, y, 115) {
                        continue;
                    }
                    let h = self.height_cm[self.cell_of(x, y)] as i64;
                    if best.is_none_or(|b| h > b.2) {
                        best = Some((x, y, h));
                    }
                }
            }
            if let Some((x, y, _)) = best {
                self.forts.push(Fort { x: x as i32, y: y as i32, r_m: 95, kind: FortKind::Citadel, settlement: Some(ci as u16) });
                // A military road from the citadel's gate into the town.
                let c = (64 / sp).max(1) as usize;
                if let Some(path) = self.astar((x, y), (cx, cy), c) {
                    self.paint_path(&path, 1);
                    self.tracks.push(path.iter().map(|&(x, y)| rl_core::V2::from_int(x, y)).collect());
                }
            }
            self.settlements[ci].fortified = true;
        }
        // Redoubts over the widest bridged crossings.
        let mut bridges: Vec<(i64, usize)> = self
            .bridges
            .iter()
            .enumerate()
            .map(|(i, b)| (self.river_w[self.cell_of(b.x as i64, b.y as i64)] as i64, i))
            .filter(|&(w, _)| w >= 14)
            .collect();
        bridges.sort_by_key(|&(w, i)| (std::cmp::Reverse(w), i));
        let want = (self.params.size_m / 3_000).max(2) as usize;
        let mut placed = 0;
        for (_, bi) in bridges {
            if placed >= want {
                break;
            }
            let b = self.bridges[bi];
            let (bx, by) = (b.x as i64, b.y as i64);
            if self.forts.iter().any(|f| (f.x as i64 - bx).pow(2) + (f.y as i64 - by).pow(2) < 1_400i64.pow(2)) {
                continue;
            }
            let mut best: Option<(i64, i64, i64)> = None;
            for ring in [260i64, 380, 500] {
                for &(dx, dy) in &DIRS24 {
                    let (x, y) = (bx + dx * ring / 1024, by + dy * ring / 1024);
                    if !self.fort_site_ok(x, y, 40) {
                        continue;
                    }
                    let h = self.height_cm[self.cell_of(x, y)] as i64;
                    if best.is_none_or(|b| h > b.2) {
                        best = Some((x, y, h));
                    }
                }
            }
            if let Some((x, y, _)) = best {
                self.forts.push(Fort { x: x as i32, y: y as i32, r_m: 26, kind: FortKind::Redoubt, settlement: None });
                placed += 1;
            }
        }
        // Paint the ramparts; roads pass through gates; interiors are cleared.
        for fi in 0..self.forts.len() {
            let f = self.forts[fi];
            let (fx, fy, r) = (f.x as i64, f.y as i64, f.r_m as i64);
            let reach = r + RAMPART_HALF_M + sp;
            let n = self.n as i64;
            for j in ((fy - reach) / sp).max(0)..=((fy + reach) / sp).min(n - 1) {
                for i in ((fx - reach) / sp).max(0)..=((fx + reach) / sp).min(n - 1) {
                    let (x, y) = (i * sp, j * sp);
                    let d = crate::isqrt((x - fx).pow(2) + (y - fy).pow(2));
                    let k = self.idx(i as usize, j as usize);
                    let g = self.ground[k];
                    if g.is_water() || matches!(g, Ground::Bridge | Ground::Ford) || self.road_class[k] >= 1 {
                        continue;
                    }
                    if (d - r).abs() <= RAMPART_HALF_M {
                        self.ground[k] = Ground::Fort;
                    } else if d < r - RAMPART_HALF_M && f.kind != FortKind::TownWall {
                        self.ground[k] = Ground::Grass; // the parade
                    }
                }
            }
        }
    }

    /// Dry, open, not too steep ground for a fort of radius `r`.
    fn fort_site_ok(&self, x: i64, y: i64, r: i64) -> bool {
        let size = self.params.size_m;
        if x < r || y < r || x > size - r || y > size - r {
            return false;
        }
        for &(dx, dy) in DIRS24.iter().step_by(3) {
            for rr in [0, r / 2, r + 10] {
                let k = self.cell_of(x + dx * rr / 1024, y + dy * rr / 1024);
                let g = self.ground[k];
                if g.is_water() || matches!(g, Ground::Town | Ground::Bridge | Ground::Fort | Ground::Marsh | Ground::Swamp | Ground::Beach)
                    || self.height_cm[k] < 300
                {
                    return false;
                }
            }
        }
        let n = self.n;
        let k = self.cell_of(x, y);
        self.slope_permille(k % n, k / n) < 260
    }
}

/// 24 unit directions × 1024, every 15°.
pub(crate) const DIRS24: [(i64, i64); 24] = [
    (1024, 0),
    (989, 265),
    (887, 512),
    (724, 724),
    (512, 887),
    (265, 989),
    (0, 1024),
    (-265, 989),
    (-512, 887),
    (-724, 724),
    (-887, 512),
    (-989, 265),
    (-1024, 0),
    (-989, -265),
    (-887, -512),
    (-724, -724),
    (-512, -887),
    (-265, -989),
    (0, -1024),
    (265, -989),
    (512, -887),
    (724, -724),
    (887, -512),
    (989, -265),
];
