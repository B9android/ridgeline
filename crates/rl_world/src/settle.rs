//! The farmland around the settlements `history` leaves standing.

use crate::noise::value_noise;
use crate::{Ground, World, isqrt};
use rl_core::{Stream, stream_seed};

impl World {
    /// Built-up cores, then fields, pastures and orchards in a ragged ring.
    pub(crate) fn land_use(&mut self) {
        let sp = self.params.spacing_m;
        let seed = stream_seed(self.params.seed, Stream::WorldDetail, 2);
        let towns: Vec<(i64, i64, i64, i64)> = self
            .settlements
            .iter()
            .map(|s| {
                let farm = if s.city { 1_350 } else { [1_050i64, 760, 480][s.rank as usize] };
                (s.pos.x.to_num(), s.pos.y.to_num(), s.core_m, farm)
            })
            .collect();
        for j in 0..self.n {
            for i in 0..self.n {
                let k = self.idx(i, j);
                let (x, y) = (i as i64 * sp, j as i64 * sp);
                let g = self.ground[k];
                for &(tx, ty, core, farm) in &towns {
                    let d2 = (tx - x).pow(2) + (ty - y).pow(2);
                    if d2 > farm * farm * 9 / 4 {
                        continue;
                    }
                    // Ragged edges, not circles.
                    let wobble = 1_000 + value_noise(seed ^ 9, x, y, 420) / 64; // ~0.5..1.5 x1000
                    let core_w = core * (1_000 + value_noise(seed ^ 10, x, y, 160) / 160) / 1_000;
                    let farm = farm * wobble / 1_000;
                    if d2 < core_w * core_w && matches!(g, Ground::Grass | Ground::Forest | Ground::Road | Ground::Heath | Ground::Field | Ground::Pasture) {
                        self.ground[k] = Ground::Town;
                        break;
                    } else if d2 < farm * farm && matches!(g, Ground::Grass | Ground::Forest | Ground::Heath) {
                        let d = isqrt(d2);
                        self.ground[k] = self.farm_cover(seed, x, y, d - core, self.wet[k] as i64, self.slope_permille(i, j));
                    }
                }
            }
        }
    }

    /// What a farmed cell grows: orchards near the houses, pasture on wet or
    /// sloping ground and in the hedged country, ploughland elsewhere.
    pub(crate) fn farm_cover(&self, seed: u64, x: i64, y: i64, from_edge: i64, wet: i64, slope: i64) -> Ground {
        let patch = value_noise(seed, x, y, 260);
        if patch < -12_000 {
            return Ground::Grass; // commons and waste
        }
        if from_edge < 160 && value_noise(seed ^ 4, x, y, 120) > 9_000 {
            Ground::Orchard
        } else if wet > 150 || slope > 90 || value_noise(seed ^ 5, x, y, 380) > 7_000 {
            Ground::Pasture
        } else {
            Ground::Field
        }
    }
}
