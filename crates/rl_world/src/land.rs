//! Natural land cover from height, slope, wetness and noise.

use crate::noise::{fbm, value_noise};
use crate::{Ground, World};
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
                } else if h > TREE_LINE_CM + value_noise(seed ^ 13, x, y, 400) / 8 {
                    if slope > 520 || value_noise(seed ^ 14, x, y, 180) > 16_000 { Ground::Rock } else { Ground::Alpine }
                } else if wet > 140 && slope < 60 && h < 20_000 {
                    // Wet bottoms: alder carr where the noise says so, reeds elsewhere.
                    if value_noise(seed ^ 3, x, y, 520) > 0 { Ground::Swamp } else { Ground::Marsh }
                } else if h < 9_000 && slope < 35 && value_noise(seed ^ 15, x, y, 800) > 13_000 - wet * 40 {
                    // Fens on the flat lowland bottoms.
                    if value_noise(seed ^ 3, x, y, 300) > 4_000 { Ground::Swamp } else { Ground::Marsh }
                } else if fbm(seed ^ 5, x, y, 1_100, 3) > 2_500 - (h / 4).min(9_000) - slope.min(300) * 12 {
                    Ground::Forest
                } else if h > 14_000 && wet < 70 && fbm(seed ^ 6, x, y, 900, 2) > 6_000 {
                    Ground::Heath
                } else {
                    Ground::Grass
                };
                self.ground[k] = g;
            }
        }
    }
}
