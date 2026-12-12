//! Rock and minerals: the island's bedrock in provinces (granite and slate
//! in the massif, sandstone and limestone in the hills, chalk and clay in the
//! vales), alluvium laid down by the rivers, and the ores, coal, salt and
//! stone that drew miners and quarrymen. Rock sets how fertile the soil is,
//! what grows wild, what the houses are built of, and where mines open in
//! the island's history.

use crate::noise::value_noise;
use crate::{World, isqrt};
use rl_core::{Rng, Stream, lattice, stream_seed};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Rock {
    /// River silt and coastal flats: the richest soil.
    Alluvium,
    /// Heavy clay vales: good wheat land, wet and wooded when left.
    Clay,
    /// Chalk downs: thin soil, short turf, sheep.
    Chalk,
    /// Limestone: dry pasture, caves, building stone.
    Limestone,
    /// Sandstone: light soil, heath and pine; iron and coal.
    Sandstone,
    /// Slate: hard hills, poor soil, roofing quarries.
    Slate,
    /// Granite: moor and tor; tin, copper, silver.
    Granite,
    /// Old lava: dark, fertile soil.
    Basalt,
}

impl Rock {
    pub const ALL: [Rock; 8] =
        [Rock::Alluvium, Rock::Clay, Rock::Chalk, Rock::Limestone, Rock::Sandstone, Rock::Slate, Rock::Granite, Rock::Basalt];
    pub fn name(self) -> &'static str {
        match self {
            Rock::Alluvium => "alluvium",
            Rock::Clay => "clay",
            Rock::Chalk => "chalk",
            Rock::Limestone => "limestone",
            Rock::Sandstone => "sandstone",
            Rock::Slate => "slate",
            Rock::Granite => "granite",
            Rock::Basalt => "basalt",
        }
    }
    /// How well the soil over it feeds people, %.
    pub fn fertility(self) -> i64 {
        match self {
            Rock::Alluvium => 140,
            Rock::Basalt => 125,
            Rock::Clay => 115,
            Rock::Chalk => 90,
            Rock::Limestone => 85,
            Rock::Sandstone => 70,
            Rock::Slate => 60,
            Rock::Granite => 55,
        }
    }
    /// Building stone colour (sRGB) for walls of this rock.
    pub fn stone_rgb(self) -> [u8; 3] {
        match self {
            Rock::Alluvium | Rock::Clay => [176, 120, 96], // brick
            Rock::Chalk => [226, 222, 208],                // flint and chalk
            Rock::Limestone => [214, 202, 172],
            Rock::Sandstone => [190, 140, 104],
            Rock::Slate => [120, 122, 128],
            Rock::Granite => [168, 164, 158],
            Rock::Basalt => [92, 90, 92],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Mineral {
    Iron,
    Copper,
    Tin,
    Silver,
    Gold,
    Coal,
    Salt,
    /// Dressed stone and marble.
    Stone,
    /// Roofing slate.
    Slate,
}

impl Mineral {
    pub fn name(self) -> &'static str {
        match self {
            Mineral::Iron => "iron",
            Mineral::Copper => "copper",
            Mineral::Tin => "tin",
            Mineral::Silver => "silver",
            Mineral::Gold => "gold",
            Mineral::Coal => "coal",
            Mineral::Salt => "salt",
            Mineral::Stone => "stone",
            Mineral::Slate => "slate",
        }
    }
    /// What working it is called.
    pub fn works(self) -> &'static str {
        match self {
            Mineral::Stone | Mineral::Slate => "quarry",
            Mineral::Salt => "salt pans",
            Mineral::Coal => "colliery",
            _ => "mine",
        }
    }
    /// What a find is worth to the people who work it (drives growth), %.
    pub fn value(self) -> i64 {
        match self {
            Mineral::Gold => 260,
            Mineral::Silver => 200,
            Mineral::Tin | Mineral::Copper => 150,
            Mineral::Iron => 140,
            Mineral::Coal => 120,
            Mineral::Salt => 130,
            Mineral::Stone | Mineral::Slate => 90,
        }
    }
}

/// A body of ore, coal, salt or good stone.
#[derive(Clone, Copy, Debug)]
pub struct Deposit {
    pub x: i32,
    pub y: i32,
    pub kind: Mineral,
    /// 1..=3: a pocket, a seam, a lode.
    pub richness: u8,
}

impl World {
    /// Rock provinces: warped Voronoi cells, each a rock chosen from the
    /// height of its heart.
    pub(crate) fn geology(&mut self) {
        let n = self.n;
        let size = self.params.size_m;
        let seed = stream_seed(self.params.seed, Stream::WorldShape, 40);
        let mut rng = Rng::new(seed);
        let count = (8 + size / 1_536).clamp(8, 48) as usize;
        let mut hearts: Vec<(i64, i64, Rock)> = Vec::with_capacity(count);
        for _ in 0..count {
            let x = size / 10 + rng.below((size * 8 / 10) as u64) as i64;
            let y = size / 10 + rng.below((size * 8 / 10) as u64) as i64;
            let h = self.height_cm[self.cell_of(x, y)] as i64;
            let roll = rng.below(100) as i64;
            let rock = if h > 26_000 {
                [Rock::Granite, Rock::Granite, Rock::Granite, Rock::Slate, Rock::Slate, Rock::Basalt][(roll % 6) as usize]
            } else if h > 11_000 {
                [Rock::Sandstone, Rock::Limestone, Rock::Slate, Rock::Sandstone, Rock::Limestone, Rock::Granite, Rock::Basalt][(roll % 7) as usize]
            } else {
                [Rock::Chalk, Rock::Clay, Rock::Limestone, Rock::Clay, Rock::Sandstone, Rock::Chalk][(roll % 6) as usize]
            };
            hearts.push((x, y, rock));
        }
        let warp = size / 14;
        let mut rock = vec![Rock::Clay as u8; n * n];
        for j in 0..n {
            for i in 0..n {
                let (x, y) = self.sample_m(i, j);
                let wx = x + value_noise(seed ^ 1, x, y, 1_900) * warp / 32_768;
                let wy = y + value_noise(seed ^ 2, x, y, 1_900) * warp / 32_768;
                let mut best = (i64::MAX, Rock::Clay);
                for &(hx, hy, r) in &hearts {
                    let d = (hx - wx).pow(2) + (hy - wy).pow(2);
                    if d < best.0 {
                        best = (d, r);
                    }
                }
                rock[j * n + i] = best.1 as u8;
            }
        }
        self.rock = rock;
    }

    /// After the rivers: silt on the flood plains and the coastal flats.
    pub(crate) fn alluvium(&mut self) {
        for k in 0..self.n * self.n {
            let h = self.height_cm[k] as i64;
            if h > 0 && h < 7_000 && (self.wet[k] > 150 || (h < 1_200 && self.wet[k] > 110)) {
                self.rock[k] = Rock::Alluvium as u8;
            }
        }
    }

    /// Ores where the rocks say, a few per province, and salt on flat shores.
    pub(crate) fn find_deposits(&mut self) {
        let n = self.n;
        let sp = self.params.spacing_m;
        let seed = stream_seed(self.params.seed, Stream::WorldShape, 41);
        let step = (320 / sp).max(1) as usize;
        let mut cands: Vec<(i64, usize, Mineral)> = Vec::new();
        for j in (step..n - step).step_by(step) {
            for i in (step..n - step).step_by(step) {
                let k = self.idx(i, j);
                let h = self.height_cm[k] as i64;
                if h <= 200 || self.lake_id[k] > 0 || self.river_w[k] > 0 {
                    continue;
                }
                let r = lattice(seed, i as i64, j as i64);
                let roll = (r & 0xFF) as usize;
                let slope = self.slope_permille(i, j);
                let kind = match self.rock_at_k(k) {
                    Rock::Granite => [Mineral::Tin, Mineral::Copper, Mineral::Tin, Mineral::Silver, Mineral::Copper, Mineral::Gold][roll % 6],
                    Rock::Slate => [Mineral::Slate, Mineral::Slate, Mineral::Copper, Mineral::Silver][roll % 4],
                    Rock::Sandstone => [Mineral::Iron, Mineral::Coal, Mineral::Iron, Mineral::Stone][roll % 4],
                    Rock::Limestone => [Mineral::Stone, Mineral::Stone, Mineral::Iron][roll % 3],
                    Rock::Clay => [Mineral::Coal, Mineral::Coal, Mineral::Salt][roll % 3],
                    Rock::Basalt => [Mineral::Iron, Mineral::Copper, Mineral::Stone][roll % 3],
                    Rock::Chalk => [Mineral::Stone, Mineral::Salt][roll % 2],
                    Rock::Alluvium => {
                        if h < 400 && slope < 20 {
                            Mineral::Salt
                        } else {
                            continue;
                        }
                    }
                };
                // Salt needs the sea's edge; mines like a hillside to drive into.
                if kind == Mineral::Salt && h > 1_500 {
                    continue;
                }
                let score = r + slope.min(300) * 40 + h / 20;
                cands.push((score, k, kind));
            }
        }
        cands.sort_by_key(|&(s, k, _)| (std::cmp::Reverse(s), k));
        let want = (self.params.size_m / 1_200).clamp(4, 60) as usize;
        let mut out: Vec<Deposit> = Vec::new();
        for &(s, k, kind) in &cands {
            if out.len() >= want {
                break;
            }
            let (x, y) = self.sample_m(k % n, k / n);
            if out.iter().any(|d| (d.x as i64 - x).pow(2) + (d.y as i64 - y).pow(2) < 1_100i64.pow(2)) {
                continue;
            }
            let richness = 1 + (s.rem_euclid(3)) as u8;
            out.push(Deposit { x: x as i32, y: y as i32, kind, richness });
        }
        self.deposits = out;
    }

    #[inline]
    pub(crate) fn rock_at_k(&self, k: usize) -> Rock {
        Rock::ALL[self.rock.get(k).copied().unwrap_or(1) as usize % 8]
    }

    /// Bedrock at a point in metres.
    pub fn rock_at_m(&self, x: i64, y: i64) -> Rock {
        self.rock_at_k(self.cell_of(x, y))
    }

    /// Mean soil fertility (%) within `r` metres of a point: rock, rain and
    /// warmth, over dry land only. Used by settlement and history.
    pub(crate) fn fertility_around(&self, x: i64, y: i64, r: i64) -> i64 {
        let sp = self.params.spacing_m;
        let step = (r / 4 / sp).max(1);
        let (ci, cj) = (x / sp, y / sp);
        let rr = r / sp;
        let (mut sum, mut cnt) = (0i64, 0i64);
        let mut dj = -rr;
        while dj <= rr {
            let mut di = -rr;
            while di <= rr {
                let (a, b) = (ci + di, cj + dj);
                if a >= 0 && b >= 0 && a < self.n as i64 && b < self.n as i64 && di * di + dj * dj <= rr * rr {
                    let k = self.idx(a as usize, b as usize);
                    cnt += 1;
                    if self.height_cm[k] > 150 && self.lake_id[k] == 0 && self.river_w[k] == 0 {
                        sum += self.cell_fertility(k);
                    }
                }
                di += step;
            }
            dj += step;
        }
        if cnt == 0 { 0 } else { sum / cnt }
    }

    /// How well one cell feeds people, % (0 = barren).
    pub(crate) fn cell_fertility(&self, k: usize) -> i64 {
        let h = self.height_cm[k] as i64;
        let (i, j) = (k % self.n, k / self.n);
        let slope = self.slope_permille(i, j);
        let rock = self.rock_at_k(k).fertility();
        let t = self.temp_c10.get(k).copied().unwrap_or(105) as i64;
        let rain = self.rain_mm.get(k).copied().unwrap_or(850) as i64;
        // Growing warmth: best 10-18 °C; frost country is poor.
        let warmth = (100 - (t - 140).abs() * 100 / 160).clamp(10, 100);
        // Water: best 600-1100 mm.
        let water = if rain < 600 { (rain * 100 / 600).max(15) } else { (100 - (rain - 1_100).max(0) / 25).max(40) };
        let steep = (100 - slope / 4).clamp(10, 100);
        let high = (100 - (h - 15_000).max(0) / 400).clamp(5, 100);
        rock * warmth / 100 * water / 100 * steep / 100 * high / 100
    }
}

/// Distance in metres between two points.
pub(crate) fn dist_m(a: (i64, i64), b: (i64, i64)) -> i64 {
    isqrt((a.0 - b.0).pow(2) + (a.1 - b.1).pow(2))
}
