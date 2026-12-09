//! Settlements and the farmland around them.

use crate::noise::value_noise;
use crate::{Ground, Settlement, World, isqrt, place_name};
use rl_core::{Rng, Stream, V2, lattice, stream_seed};
use std::cmp::Reverse;

impl World {
    pub(crate) fn place_settlements(&mut self) {
        let sp = self.params.spacing_m;
        let step = (256 / sp) as usize;
        let mut cands: Vec<(i64, usize, usize, bool, bool)> = Vec::new();
        for j in (step..self.n - step).step_by(step) {
            for i in (step..self.n - step).step_by(step) {
                let k = self.idx(i, j);
                if !matches!(self.ground[k], Ground::Grass | Ground::Forest | Ground::Heath) {
                    continue;
                }
                let h = self.height_cm[k] as i64;
                if h > 30_000 {
                    continue;
                }
                let slope = self.slope_permille(i, j);
                // Near (but not in) a river; on the coast; flat, low-to-mid ground.
                let (mut river_near, mut coast_near, mut wet_near) = (false, false, 0i64);
                let r = 200 / sp;
                for dj in -r..=r {
                    for di in -r..=r {
                        let a = (i as i64 + di).clamp(0, self.n as i64 - 1) as usize;
                        let b = (j as i64 + dj).clamp(0, self.n as i64 - 1) as usize;
                        match self.ground[self.idx(a, b)] {
                            Ground::River => river_near = true,
                            Ground::Sea => coast_near = true,
                            Ground::Marsh | Ground::Swamp => wet_near += 1,
                            _ => {}
                        }
                    }
                }
                let score = 2_000 - slope * 8 + river_near as i64 * 1_500 + coast_near as i64 * 700 - wet_near * 30 - (h - 3_000).abs() / 4
                    + (lattice(self.params.seed ^ 77, i as i64, j as i64) / 64);
                cands.push((score, i, j, river_near, coast_near));
            }
        }
        cands.sort_by_key(|&(s, i, j, _, _)| (Reverse(s), j, i));
        let land = self.land_km2().max(1);
        let max_count = (land * 10 / 32).clamp(4, 80) as usize;
        let mut chosen: Vec<(usize, usize, bool, bool)> = Vec::new();
        for &(_, i, j, river, coast) in &cands {
            if chosen.len() >= max_count {
                break;
            }
            let (x, y) = self.sample_m(i, j);
            // Towns stand further apart than villages.
            let sep = if chosen.len() < 4 { 2_600i64 } else { 1_150 };
            if chosen.iter().all(|&(a, b, _, _)| {
                let (cx, cy) = self.sample_m(a, b);
                (cx - x).pow(2) + (cy - y).pow(2) >= sep * sep
            }) {
                chosen.push((i, j, river, coast));
            }
        }
        // The capital is the best-placed port on a river if there is one.
        if let Some(p) = chosen.iter().position(|c| c.2 && c.3).or(chosen.iter().position(|c| c.3)) {
            let c = chosen.remove(p);
            chosen.insert(0, c);
        }
        let mut rng = Rng::new(stream_seed(self.params.seed, Stream::Settlements, 0));
        let towns = (chosen.len() / 6).clamp(2, 8);
        let villages = chosen.len() * 4 / 10;
        let mut names: Vec<String> = Vec::new();
        for (n, &(i, j, river, port)) in chosen.iter().enumerate() {
            let (x, y) = self.sample_m(i, j);
            let rank = if n < towns { 0 } else if n < towns + villages { 1 } else { 2 };
            let city = n == 0;
            let mut name = place_name(&mut rng);
            while names.contains(&name) {
                name = place_name(&mut rng);
            }
            names.push(name.clone());
            let core_m = if city { 290 } else { [175i64, 100, 55][rank as usize] };
            self.settlements.push(Settlement { name, pos: V2::from_int(x, y), rank, city, port, river, fortified: false, core_m });
        }
    }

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
