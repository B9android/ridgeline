//! Climate: a prevailing wind off the sea, rain that falls where it climbs
//! the hills and fails in their lee, temperature that falls with height and
//! towards the north, and the biomes those make. The rain feeds the rivers
//! (`hydro` weights each cell's runoff by it), and the biomes steer the land
//! cover (`land`) and what the island's peoples could grow (`history`).

use crate::{World, isqrt};
use rl_core::{Rng, Stream, stream_seed};

/// Mean annual temperature at sea level on the default island, tenths °C.
pub const BASE_TEMP_C10: i32 = 105;
/// Mean annual rain over the land of the default island, mm.
pub const BASE_RAIN_MM: i64 = 850;
/// Lapse rate: tenths of a degree per 100 000 cm (1 km): 6.5 °C/km.
const LAPSE_C10_PER_KM: i64 = 65;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Biome {
    /// Bare fell above the trees: lichen, scree and snow-patch.
    Tundra,
    /// Cold pine and birch forest.
    Taiga,
    /// Wet uplands: heather, bog and bracken.
    Moorland,
    /// Oak, ash and beech: the default lowland.
    Broadleaf,
    /// Mossy oak and fern under the heaviest rain.
    Rainforest,
    /// Dry grass downs and steppe.
    Grassland,
    /// Hot dry hills: holm-oak, olive and garrigue.
    Mediterranean,
    /// Thorn and scrub on the driest ground.
    Scrubland,
}

impl Biome {
    pub const ALL: [Biome; 8] =
        [Biome::Tundra, Biome::Taiga, Biome::Moorland, Biome::Broadleaf, Biome::Rainforest, Biome::Grassland, Biome::Mediterranean, Biome::Scrubland];
    pub fn name(self) -> &'static str {
        match self {
            Biome::Tundra => "fell",
            Biome::Taiga => "pine forest",
            Biome::Moorland => "moorland",
            Biome::Broadleaf => "broadleaf woods",
            Biome::Rainforest => "wet oakwood",
            Biome::Grassland => "downs",
            Biome::Mediterranean => "maquis",
            Biome::Scrubland => "scrub",
        }
    }
}

/// The island's climate as a whole.
#[derive(Clone, Copy, Debug, Default)]
pub struct Climate {
    /// Direction the prevailing wind blows towards, unit × 1024.
    pub wind_dx: i32,
    pub wind_dy: i32,
    /// Means over the land.
    pub mean_temp_c10: i32,
    pub mean_rain_mm: i32,
    /// Difference from the default island's mean temperature, tenths °C,
    /// for the sim's weather.
    pub temp_offset_c10: i32,
}

impl Climate {
    /// A word for the climate, e.g. "cool and wet".
    pub fn describe(&self) -> String {
        let t = match self.mean_temp_c10 {
            i32::MIN..=30 => "frigid",
            31..=70 => "cold",
            71..=95 => "cool",
            96..=125 => "temperate",
            126..=155 => "warm",
            _ => "hot",
        };
        let r = match self.mean_rain_mm {
            i32::MIN..=450 => "arid",
            451..=700 => "dry",
            701..=1_050 => "moderate",
            1_051..=1_500 => "wet",
            _ => "sodden",
        };
        let wind = ["east", "north-east", "north", "north-west", "west", "south-west", "south", "south-east"];
        // The wind is named for where it blows from.
        let a = (-self.wind_dy as f64).atan2(-self.wind_dx as f64); // from-direction
        let oct = ((a / std::f64::consts::FRAC_PI_4).round() as i64).rem_euclid(8) as usize;
        format!("{t} and {r}, the wind mostly from the {}", wind[oct])
    }
}

impl World {
    /// Temperature and rain on every cell, then the biomes.
    pub(crate) fn climate(&mut self) {
        let n = self.n;
        let size = self.params.size_m;
        let g = self.settings;
        let mut rng = Rng::new(stream_seed(self.params.seed, Stream::WorldShape, 50));
        // Westerlies (blowing towards the east), give or take 56 degrees.
        let (wdx, wdy) = wind_dir(rng.below(21) as i64 - 10);
        let half = size / 2;
        // Temperature: lapse with height, a little colder to the north.
        let mut temp = vec![0i16; n * n];
        for j in 0..n {
            for i in 0..n {
                let k = self.idx(i, j);
                let (_, y) = self.sample_m(i, j);
                let north = (y - half) * 6 / half.max(1); // ±0.6 °C
                let h = (self.height_cm[k] as i64).max(0);
                let t = BASE_TEMP_C10 as i64 + g.temp as i64 - north - h * LAPSE_C10_PER_KM / 100_000;
                temp[k] = t.clamp(-400, 400) as i16;
            }
        }
        // Rain on a coarse grid: follow the wind in from upwind, wringing the
        // air out where it climbs and drying it in the lee.
        let cs = 128i64;
        let gn = (size / cs) as usize + 1;
        let hgt = |x: i64, y: i64| -> i64 {
            if x < 0 || y < 0 || x > size || y > size {
                return -2_000;
            }
            self.height_cm[self.cell_of(x, y)] as i64
        };
        let steps = 40i64;
        let stride = 160i64;
        let mut coarse = vec![0i64; gn * gn];
        for gj in 0..gn {
            for gi in 0..gn {
                let (px, py) = (gi as i64 * cs, gj as i64 * cs);
                let mut moist = 1_000i64;
                let mut prev = hgt(px - wdx * steps * stride / 1024, py - wdy * steps * stride / 1024);
                let mut rained = 0;
                for s in (0..steps).rev() {
                    let qx = px - wdx * s * stride / 1024;
                    let qy = py - wdy * s * stride / 1024;
                    let h = hgt(qx, qy);
                    if h <= 0 {
                        moist = (moist + 60).min(1_000);
                        rained = 0;
                    } else {
                        let lift = (h - prev).max(0);
                        rained = moist * (10 + lift / 30) / 1_000;
                        moist = (moist - rained).max(120);
                    }
                    prev = h;
                }
                // Local rain: what the last step wrung out plus a share of
                // what the air still holds; heights catch more.
                let h = hgt(px, py).max(0);
                coarse[gj * gn + gi] = rained * 4 + moist / 2 + h / 120;
            }
        }
        // Bilinear onto the fine grid.
        let mut raw = vec![0i64; n * n];
        let (mut sum, mut cnt) = (0i64, 0i64);
        for j in 0..n {
            for i in 0..n {
                let (x, y) = self.sample_m(i, j);
                let (gx, gy) = ((x / cs) as usize, (y / cs) as usize);
                let (fx, fy) = (x % cs, y % cs);
                let at = |a: usize, b: usize| coarse[b.min(gn - 1) * gn + a.min(gn - 1)];
                let top = at(gx, gy) * (cs - fx) + at(gx + 1, gy) * fx;
                let bot = at(gx, gy + 1) * (cs - fx) + at(gx + 1, gy + 1) * fx;
                let v = (top * (cs - fy) + bot * fy) / (cs * cs);
                let k = self.idx(i, j);
                raw[k] = v;
                if self.height_cm[k] > 0 {
                    sum += v;
                    cnt += 1;
                }
            }
        }
        let mean = (sum / cnt.max(1)).max(1);
        let target = BASE_RAIN_MM * g.rain as i64 / 100;
        let mut rain = vec![0u16; n * n];
        for k in 0..n * n {
            // Keep the contrast but soften it: half the local departure.
            let v = target * (mean + (raw[k] - mean) * 6 / 10) / mean;
            rain[k] = v.clamp(80, 6_000) as u16;
        }
        self.temp_c10 = temp;
        self.rain_mm = rain;
        let (mut ts, mut rs, mut c) = (0i64, 0i64, 0i64);
        for k in 0..n * n {
            if self.height_cm[k] > 0 {
                ts += self.temp_c10[k] as i64;
                rs += self.rain_mm[k] as i64;
                c += 1;
            }
        }
        let c = c.max(1);
        self.climate = Climate {
            wind_dx: wdx as i32,
            wind_dy: wdy as i32,
            mean_temp_c10: (ts / c) as i32,
            mean_rain_mm: (rs / c) as i32,
            temp_offset_c10: g.temp,
        };
    }

    /// Biomes from temperature, rain and rock (after the rivers, which do not
    /// change them, and before land cover, which reads them).
    pub(crate) fn biomes(&mut self) {
        let n = self.n;
        let mut out = vec![Biome::Broadleaf as u8; n * n];
        for k in 0..n * n {
            let t = self.temp_c10[k] as i64;
            let r = self.rain_mm[k] as i64;
            let h = self.height_cm[k] as i64;
            let rock = self.rock_at_k(k);
            let acid = matches!(rock, crate::Rock::Granite | crate::Rock::Sandstone | crate::Rock::Slate);
            let b = if t < 20 {
                Biome::Tundra
            } else if t < 60 {
                if r < 450 {
                    Biome::Tundra
                } else if r > 1_250 && acid {
                    Biome::Moorland
                } else {
                    Biome::Taiga
                }
            } else if t < 145 {
                if r < 430 {
                    Biome::Grassland
                } else if matches!(rock, crate::Rock::Chalk) && r < 900 {
                    Biome::Grassland
                } else if r > 1_550 {
                    if h > 22_000 && acid { Biome::Moorland } else { Biome::Rainforest }
                } else if h > 26_000 && r > 1_000 && acid {
                    Biome::Moorland
                } else {
                    Biome::Broadleaf
                }
            } else if r < 330 {
                Biome::Scrubland
            } else if r < 800 {
                Biome::Mediterranean
            } else {
                Biome::Broadleaf
            };
            out[k] = b as u8;
        }
        self.biome = out;
    }

    #[inline]
    pub(crate) fn biome_k(&self, k: usize) -> Biome {
        Biome::ALL[self.biome.get(k).copied().unwrap_or(3) as usize % 8]
    }

    /// The biome at a point in metres.
    pub fn biome_at_m(&self, x: i64, y: i64) -> Biome {
        self.biome_k(self.cell_of(x, y))
    }
    /// Mean annual temperature at a point, °C.
    pub fn temp_at_m(&self, x: i64, y: i64) -> f32 {
        self.temp_c10.get(self.cell_of(x, y)).copied().unwrap_or(BASE_TEMP_C10 as i16) as f32 / 10.0
    }
    /// Mean annual rain at a point, mm.
    pub fn rain_at_m(&self, x: i64, y: i64) -> i64 {
        self.rain_mm.get(self.cell_of(x, y)).copied().unwrap_or(BASE_RAIN_MM as u16) as i64
    }
}

/// Unit vector × 1024 for `k` 64ths of a turn anticlockwise from due east.
fn wind_dir(k: i64) -> (i64, i64) {
    // Quarter-wave sine table, × 1024, 17 entries (0..=16 of 64ths).
    const S: [i64; 17] = [0, 100, 200, 297, 392, 483, 569, 650, 724, 792, 851, 903, 946, 980, 1004, 1019, 1024];
    let sin = |k: i64| -> i64 {
        let k = k.rem_euclid(64);
        match k {
            0..=16 => S[k as usize],
            17..=32 => S[(32 - k) as usize],
            33..=48 => -S[(k - 32) as usize],
            _ => -S[(64 - k) as usize],
        }
    };
    let (dx, dy) = (sin(k + 16), sin(k));
    let l = isqrt(dx * dx + dy * dy).max(1);
    (dx * 1024 / l, dy * 1024 / l)
}
