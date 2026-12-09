//! Natural land cover from height, slope, wetness and noise.

use crate::noise::{fbm, value_noise};
use crate::{Biome, Ground, Rock, World};
use rl_core::{Stream, stream_seed};

/// Above this the woods thin into high meadow and scree, centimetres.
pub const TREE_LINE_CM: i64 = 52_000;

impl World {
    pub(crate) fn classify(&mut self) {
        let seed = stream_seed(self.params.seed, Stream::WorldDetail, 1);
        for j in 0..self.n {
            for i in 0..self.n {
                let k = self.idx(i, j);
                let h = self.height_cm[k] as i64;
                let (x, y) = self.sample_m(i, j);
                let slope = self.slope_permille(i, j);
                let wet = self.wet[k] as i64;
                // climate: the tree line follows the warmth, and the biome and
                // the rock set how much of the wild land is wooded or heath.
                let sea_t = self.temp_c10[k] as i64 + h.max(0) * 65 / 100_000;
                // (A quarter of the lapse rate: cold islands keep their lowland pine.)
                let tree_line = TREE_LINE_CM + (sea_t - crate::climate::BASE_TEMP_C10 as i64) * 100_000 / 65 / 4;
                let biome = self.biome_k(k);
                let rock = self.rock_at_k(k);
                let wood = (100 - self.settings.forest as i64) * 60
                    + match biome {
                        Biome::Broadleaf => 0,
                        Biome::Rainforest => -2_500,
                        Biome::Taiga => -1_500,
                        Biome::Moorland => 3_500,
                        Biome::Grassland => 5_000,
                        Biome::Mediterranean => 3_500,
                        Biome::Scrubland => 9_000,
                        Biome::Tundra => 6_000,
                    }
                    + match rock {
                        Rock::Chalk => 2_000,
                        Rock::Clay => -800,
                        Rock::Limestone => 800,
                        _ => 0,
                    };
                // Heath: the default upland rule, or low ground in the
                // moor, maquis and scrub.
                let heath_at = match biome {
                    Biome::Moorland => Some(-2_000),
                    Biome::Mediterranean => Some(1_500),
                    Biome::Scrubland => Some(-6_000),
                    Biome::Tundra => Some(-4_000),
                    _ => None,
                };
                let g = if self.lake_id[k] > 0 {
                    Ground::Lake
                } else if self.river_w[k] > 0 {
                    Ground::River
                } else if h < 0 {
                    Ground::Sea
                } else if h < 180 {
                    // Salt marsh where rivers reach a flat shore.
                    if wet > 200 && slope < 15 { Ground::Marsh } else { Ground::Beach }
                } else if slope > 480 + (h - 20_000).clamp(0, 30_000) / 120 {
                    // Crags; high slopes keep a skin of scree and turf a little longer.
                    Ground::Rock
                } else if h > tree_line + value_noise(seed ^ 13, x, y, 400) / 8 {
                    if slope > 520 || value_noise(seed ^ 14, x, y, 180) > 16_000 { Ground::Rock } else { Ground::Alpine }
                } else if wet > 140 && slope < 60 && h < 20_000 {
                    // Wet bottoms: alder carr where the noise says so, reeds elsewhere.
                    if value_noise(seed ^ 3, x, y, 520) > 0 { Ground::Swamp } else { Ground::Marsh }
                } else if h < 9_000 && slope < 35 && value_noise(seed ^ 15, x, y, 800) > 13_000 - wet * 40 {
                    // Fens on the flat lowland bottoms.
                    if value_noise(seed ^ 3, x, y, 300) > 4_000 { Ground::Swamp } else { Ground::Marsh }
                } else if fbm(seed ^ 5, x, y, 1_100, 3) > 2_500 - (h / 4).min(9_000) - slope.min(300) * 12 + wood {
                    Ground::Forest
                } else if h > 14_000 && wet < 70 && fbm(seed ^ 6, x, y, 900, 2) > 6_000 {
                    Ground::Heath
                } else if let Some(at) = heath_at
                    && fbm(seed ^ 6, x, y, 900, 2) > at
                {
                    Ground::Heath
                } else {
                    Ground::Grass
                };
                self.ground[k] = g;
            }
        }
    }
}
