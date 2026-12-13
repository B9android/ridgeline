//! What the sim and the renderer ask of the ground. Integer maths only.

use crate::forts::RAMPART_HALF_M;
use crate::noise::value_noise;
use crate::{BCELL_M, Building, FortKind, Ground, World, isqrt, seg_dist2};
use rl_core::{Fx, Stream, V2, fxi, stream_seed};

/// The state of the ground from the weather: how much rain it has soaked
/// up, how deep the snow lies and how high the rivers run. The sim's
/// weather fills it in; `Conditions::DRY` is a fine summer day.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Conditions {
    /// 0..=100: how saturated the soil is.
    pub mud_pct: i64,
    /// Lying snow, centimetres.
    pub snow_cm: i64,
    /// 0..=100: how far the rivers are above their summer level.
    pub flood_pct: i64,
}

impl Conditions {
    pub const DRY: Conditions = Conditions { mud_pct: 0, snow_cm: 0, flood_pct: 0 };
}

impl World {
    /// Height in centimetres at a point given in centimetres. Pure integer maths.
    pub fn height_cm_at(&self, x_cm: i64, y_cm: i64) -> i64 {
        let sp = self.params.spacing_m * 100;
        let max = (self.n as i64 - 1) * sp;
        let x = x_cm.clamp(0, max);
        let y = y_cm.clamp(0, max);
        let i = ((x / sp) as usize).min(self.n - 2);
        let j = ((y / sp) as usize).min(self.n - 2);
        let fx_ = x - i as i64 * sp;
        let fy_ = y - j as i64 * sp;
        let h00 = self.height_cm[self.idx(i, j)] as i64;
        let h10 = self.height_cm[self.idx(i + 1, j)] as i64;
        let h01 = self.height_cm[self.idx(i, j + 1)] as i64;
        let h11 = self.height_cm[self.idx(i + 1, j + 1)] as i64;
        let top = h00 * (sp - fx_) + h10 * fx_;
        let bot = h01 * (sp - fx_) + h11 * fx_;
        let base = (top * (sp - fy_) + bot * fy_) / (sp * sp);
        if base <= 0 || self.flat {
            return base;
        }
        // Battle-scale detail: small undulations, generated from the seed.
        let seed = stream_seed(self.params.seed, Stream::WorldDetail, 9);
        let (xm, ym) = (x / 100, y / 100);
        let detail = value_noise(seed, xm, ym, 40) * 90 / 32_768 + value_noise(seed ^ 1, xm, ym, 11) * 18 / 32_768;
        base + detail
    }

    /// Sim query: height in metres, fixed point.
    pub fn height_at(&self, p: V2) -> Fx {
        let (x, y) = cm(p);
        Fx::from_num(self.height_cm_at(x, y)) / fxi(100)
    }

    /// Render query: the same function, converted to f32 metres.
    pub fn height_f32(&self, x_m: f32, y_m: f32) -> f32 {
        self.height_cm_at((x_m * 100.0) as i64, (y_m * 100.0) as i64) as f32 / 100.0
    }

    pub fn ground_at_m(&self, x_m: i64, y_m: i64) -> Ground {
        self.ground[self.cell_of(x_m, y_m)]
    }

    /// Water too deep for formed men to wade, and whether a road runs
    /// there (a bridge deck may lie over it): sea, lake, or a river wider
    /// than 8 m (going 20% or less). One grid lookup, for hot loops.
    pub fn deep_water_cell(&self, p: V2) -> (bool, bool) {
        let k = self.cell_of(p.x.to_num(), p.y.to_num());
        let deep = match self.ground[k] {
            Ground::Sea | Ground::Lake => true,
            Ground::River => self.river_w[k] > 8,
            _ => false,
        };
        (deep, deep && self.road_class[k] > 0)
    }

    pub fn ground_at(&self, p: V2) -> Ground {
        self.ground_at_m(p.x.to_num(), p.y.to_num())
    }

    /// Road class at a point: 0 none, 1 track, 2 road, 3 highway.
    pub fn road_class_at(&self, p: V2) -> u8 {
        self.road_class[self.cell_of(p.x.to_num(), p.y.to_num())]
    }

    /// Water surface of the lake at a sample, if it is one, centimetres.
    pub fn lake_level_cm(&self, x_m: i64, y_m: i64) -> Option<i32> {
        let id = self.lake_id[self.cell_of(x_m, y_m)];
        (id > 0).then(|| self.lakes[id as usize - 1].level_cm)
    }

    /// Movement multiplier for formed infantry on this ground in dry weather, percent.
    pub fn going_percent(&self, p: V2) -> i64 {
        self.going_in(p, &Conditions::DRY)
    }

    /// Movement multiplier for formed infantry on this ground under these
    /// conditions, percent. Highways are metalled and shrug off rain; dirt
    /// roads and ploughland turn to glue; snow slows everything; floods
    /// close the fords.
    pub fn going_in(&self, p: V2, c: &Conditions) -> i64 {
        self.going_cell(self.cell_of(p.x.to_num(), p.y.to_num()), c)
    }

    pub fn going_cell(&self, k: usize, c: &Conditions) -> i64 {
        let g = self.ground[k];
        let rc = self.road_class[k] as i64;
        let mut base = match g {
            Ground::River => match self.river_w[k] {
                0..=8 => 45,
                9..=24 => 20,
                _ => 8,
            },
            Ground::Lake => 4,
            Ground::Sea => 0,
            Ground::Bridge => 110,
            Ground::Ford => 40,
            _ if rc > 0 => [100, 105, 115, 120][rc as usize],
            Ground::Road => 115,
            Ground::Grass => 100,
            Ground::Beach => 90,
            Ground::Town => 95,
            Ground::Field => 85,
            Ground::Pasture => 95,
            Ground::Orchard => 75,
            Ground::Heath => 80,
            Ground::Forest => 55,
            Ground::Swamp => 25,
            Ground::Marsh => 35,
            Ground::Rock => 45,
            Ground::Alpine => 60,
            Ground::Fort => 50,
        };
        if c.mud_pct > 0 {
            let soak: i64 = match g {
                _ if rc >= 3 || g == Ground::Bridge => 8,
                Ground::Ford | Ground::River | Ground::Lake | Ground::Sea => 0,
                _ if rc > 0 => 70,
                Ground::Field => 80,
                Ground::Orchard => 60,
                Ground::Pasture | Ground::Grass => 50,
                Ground::Heath | Ground::Marsh | Ground::Swamp => 45,
                Ground::Forest | Ground::Fort => 30,
                Ground::Town => 25,
                _ => 10,
            };
            // Wet bottoms go first; a dry ridge stays firm longer.
            let soak = soak * (140 + self.wet[k] as i64) / 270;
            let mud = (c.mud_pct.clamp(0, 100) * soak / 100).min(100);
            base = base * (100 - mud * 55 / 100) / 100;
        }
        if c.snow_cm > 0 {
            let s = c.snow_cm.min(80);
            let k = if rc > 0 || g == Ground::Bridge { 35 } else { 70 };
            base = base * (100 - s * k / 100) / 100;
        }
        if c.flood_pct > 0 {
            let f = c.flood_pct.clamp(0, 100);
            base = match g {
                Ground::River => base * (100 - f * 7 / 10) / 100,
                Ground::Ford if f >= 50 => 10,
                Ground::Ford => base * (100 - f) / 100,
                Ground::Marsh | Ground::Swamp => base * (100 - f / 2) / 100,
                _ => base,
            };
        }
        base.max(0)
    }

    /// How much the ground shelters a man standing here from fire, percent:
    /// a wall or house, a fort's parapet, the trees of a wood.
    pub fn cover_percent(&self, p: V2) -> i64 {
        let (x, y): (i64, i64) = (p.x.to_num(), p.y.to_num());
        let g = self.ground_at_m(x, y);
        let mut c = match g {
            Ground::Town => 35,
            Ground::Forest => 30,
            Ground::Swamp => 20,
            Ground::Orchard => 15,
            Ground::Fort => 70,
            Ground::Rock => 20,
            Ground::Alpine => 10,
            _ => 0,
        };
        if c < 60 && self.building_near((x * 10, y * 10), 40).is_some() {
            c = 60;
        }
        for f in &self.forts {
            let d = isqrt((f.x as i64 - x).pow(2) + (f.y as i64 - y).pow(2));
            let r = f.r_m as i64;
            c = c.max(match f.kind {
                FortKind::Redoubt | FortKind::Citadel if (d - r).abs() <= RAMPART_HALF_M + 2 => 75,
                FortKind::Redoubt | FortKind::Citadel if d < r => 55,
                FortKind::TownWall if (d - r).abs() <= RAMPART_HALF_M + 4 => 65,
                _ => 0,
            });
        }
        c
    }

    /// What foraging parties find here, percent of a full day's ration.
    pub fn forage_percent(&self, p: V2) -> i64 {
        match self.ground_at(p) {
            Ground::Field | Ground::Town => 55,
            Ground::Pasture | Ground::Orchard => 50,
            Ground::Grass | Ground::Road | Ground::Bridge => 35,
            Ground::Forest => 22,
            Ground::Fort => 20,
            Ground::Heath => 15,
            Ground::Swamp | Ground::Marsh => 12,
            Ground::Beach | Ground::Alpine => 8,
            _ => 5,
        }
    }

    /// Soft ground swallows a round shot at its first graze.
    pub fn soft_ground(&self, p: V2) -> bool {
        matches!(
            self.ground_at(p),
            Ground::Marsh
                | Ground::Field
                | Ground::Beach
                | Ground::Forest
                | Ground::River
                | Ground::Sea
                | Ground::Lake
                | Ground::Swamp
                | Ground::Orchard
                | Ground::Ford
                | Ground::Heath
        )
    }

    /// Does a building stand within `margin_dm` of this point (decimetres)?
    pub fn building_near(&self, p_dm: (i64, i64), margin_dm: i64) -> Option<usize> {
        if self.bgrid_n == 0 {
            return None;
        }
        let c = BCELL_M * 10;
        let (i, j) = (p_dm.0 / c, p_dm.1 / c);
        let n = self.bgrid_n as i64;
        if i < 0 || j < 0 || i >= n || j >= n {
            return None;
        }
        let cell = (j * n + i) as usize;
        let (s, e) = (self.bgrid_start[cell] as usize, self.bgrid_start[cell + 1] as usize);
        self.bgrid_ids[s..e].iter().map(|&id| id as usize).find(|&id| inside(&self.buildings[id], p_dm, margin_dm))
    }

    /// Ids of the buildings indexed in the 64 m cells round a point (metres).
    pub fn buildings_around(&self, x_m: i64, y_m: i64, r_m: i64) -> Vec<usize> {
        let mut out = Vec::new();
        if self.bgrid_n == 0 {
            return out;
        }
        let n = self.bgrid_n as i64;
        for j in ((y_m - r_m) / BCELL_M).max(0)..=((y_m + r_m) / BCELL_M).min(n - 1) {
            for i in ((x_m - r_m) / BCELL_M).max(0)..=((x_m + r_m) / BCELL_M).min(n - 1) {
                let cell = (j * n + i) as usize;
                for &id in &self.bgrid_ids[self.bgrid_start[cell] as usize..self.bgrid_start[cell + 1] as usize] {
                    if !out.contains(&(id as usize)) {
                        out.push(id as usize);
                    }
                }
            }
        }
        out
    }

    /// Woods or buildings stand between two men whose eyes are `eye` above
    /// the ground at `a` and `b`. The sim checks the bare heightfield itself;
    /// this adds what grows and what is built on it. Men at the edge of a
    /// wood or the window of a house see out: the first and last 20 m of the
    /// line do not count.
    pub fn sight_blocked(&self, a: V2, b: V2, eye: Fx) -> bool {
        let ((ax, ay), (bx, by)) = (cm(a), cm(b));
        let eye_cm = (eye * fxi(100)).to_num::<i64>();
        let (dx, dy) = (bx - ax, by - ay);
        let len = isqrt(dx * dx + dy * dy);
        if len < 4_000 {
            return false;
        }
        let za = self.height_cm_at(ax, ay) + eye_cm;
        let zb = self.height_cm_at(bx, by) + eye_cm;
        let steps = len / 1_600 + 1;
        let step_len = len / steps;
        let mut canopy_run = 0;
        for s in 1..steps {
            let along = len * s / steps;
            if along < 2_000 || len - along < 2_000 {
                continue;
            }
            let (x, y) = (ax + dx * s / steps, ay + dy * s / steps);
            let canopy = match self.ground[self.cell_of(x / 100, y / 100)] {
                Ground::Forest => 1_500,
                Ground::Swamp => 900,
                Ground::Orchard => 500,
                _ => continue,
            };
            let z = za + (zb - za) * s / steps;
            if z < self.height_cm_at(x, y) + canopy {
                canopy_run += step_len;
                // Forty-odd metres of trees hide a battalion.
                if canopy_run > 4_500 {
                    return true;
                }
            }
        }
        // Buildings in the 64 m cells the line passes through.
        if self.bgrid_n == 0 {
            return false;
        }
        let (adm, bdm) = ((ax / 10, ay / 10), (bx / 10, by / 10));
        let n = self.bgrid_n as i64;
        let c = BCELL_M * 100;
        let mut seen: Vec<usize> = Vec::new();
        let csteps = len / (c / 2) + 1;
        for s in 0..=csteps {
            let (x, y) = (ax + dx * s / csteps, ay + dy * s / csteps);
            let (i, j) = (x / c, y / c);
            if i < 0 || j < 0 || i >= n || j >= n {
                continue;
            }
            let cell = (j * n + i) as usize;
            if seen.contains(&cell) {
                continue;
            }
            seen.push(cell);
            for &id in &self.bgrid_ids[self.bgrid_start[cell] as usize..self.bgrid_start[cell + 1] as usize] {
                let bd = &self.buildings[id as usize];
                let ctr = (bd.x_dm as i64, bd.y_dm as i64);
                let rad = (bd.half_l_dm + bd.half_w_dm) as i64 / 2;
                let (d2, t) = seg_dist2(ctr, adm, bdm);
                if d2 >= rad * rad {
                    continue;
                }
                // A man at the window of this very house sees out.
                let near_end = |p: (i64, i64)| (p.0 - ctr.0).pow(2) + (p.1 - ctr.1).pow(2) < (rad + 60).pow(2);
                if near_end(adm) || near_end(bdm) {
                    continue;
                }
                let z = za + (zb - za) * t / 1024;
                let roof = self.height_cm_at(ctr.0 * 10, ctr.1 * 10) + (bd.eave_dm as i64 + bd.ridge_dm as i64) * 5;
                if z < roof {
                    return true;
                }
            }
        }
        false
    }

    /// A land point near the island's second town, facing toward the first:
    /// where the skeleton scenario puts its troops.
    pub fn battle_site(&self) -> (V2, V2) {
        let c = V2::from_int(self.params.size_m / 2, self.params.size_m / 2);
        let a = self.settlements.first().map(|s| s.pos).unwrap_or(c);
        let b = self.settlements.get(1).map(|s| s.pos).unwrap_or(c);
        let dir = (a - b).norm();
        let dir = if dir == V2::ZERO { V2::from_int(0, 1) } else { dir };
        // history: the towns may now stand on a crooked coast. Walk from the
        // second town toward the first and take the spot with the most open,
        // dry ground within 400 m, so a small army deploys on land.
        let open = |q: V2| matches!(self.ground_at(q), Ground::Grass | Ground::Field | Ground::Road | Ground::Pasture | Ground::Heath | Ground::Orchard);
        let dry = |q: V2| !self.ground_at(q).is_water() && !matches!(self.ground_at(q), Ground::Marsh | Ground::Swamp | Ground::Beach);
        let mut best: Option<(i64, V2)> = None;
        let span: i64 = (a - b).len().to_num::<i64>().max(600);
        let right = V2::local_to_world(dir, rl_core::ONE, rl_core::ZERO);
        for step in 0..=(span / 60).min(160) {
            for lat in [0i64, -300, 300, -600, 600] {
                let q = b + dir.scale(fxi(300 + step * 60)) + right.scale(fxi(lat));
                if !open(q) {
                    continue;
                }
                // The whole deployment must stand on dry ground: 400 m either
                // side, from 120 m behind to 680 m ahead of the site.
                let mut score = 0i64;
                for fw in (-120i64..=680).step_by(80) {
                    for rt in (-400i64..=400).step_by(100) {
                        let r = q + dir.scale(fxi(fw)) + right.scale(fxi(rt));
                        score += dry(r) as i64 * 2 + open(r) as i64;
                    }
                }
                let score = score * 100 - lat.abs() / 10 - step;
                if best.is_none_or(|bb| score > bb.0) {
                    best = Some((score, q));
                }
            }
        }
        let p = best.map_or(b + dir.scale(fxi(500)), |bb| bb.1);
        (p, dir)
    }
}

/// Point (decimetres) inside a footprint grown by `margin_dm`.
fn inside(b: &Building, p: (i64, i64), margin: i64) -> bool {
    let (rx, ry) = (p.0 - b.x_dm as i64, p.1 - b.y_dm as i64);
    let along = (rx * b.ux as i64 + ry * b.uy as i64) / 1024;
    let across = (-rx * b.uy as i64 + ry * b.ux as i64) / 1024;
    along.abs() <= b.half_l_dm as i64 + margin && across.abs() <= b.half_w_dm as i64 + margin
}

/// A sim point in whole centimetres.
fn cm(p: V2) -> (i64, i64) {
    ((p.x * fxi(100)).to_num::<i64>(), (p.y * fxi(100)).to_num::<i64>())
}
