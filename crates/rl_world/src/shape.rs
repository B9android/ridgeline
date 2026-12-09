//! The island's relief: coast, lowland plains, rolling hills, ridge spines and
//! a mountain massif inland.

use crate::noise::{fbm, value_noise};
use crate::{World, isqrt};
use rl_core::{Stream, stream_seed};

/// How far the falloff pushes the coast inland, centimetres.
const SEA_OFFSET: i64 = 2_600;
/// Height the massif can add at its heart, centimetres.
const MOUNTAIN_CM: i64 = 60_000;

impl World {
    pub(crate) fn shape(&mut self) {
        let seed = stream_seed(self.params.seed, Stream::WorldShape, 0);
        let size = self.params.size_m;
        let half = size / 2;
        // Where the massif stands: a third of the way out from the centre.
        let mut rng = rl_core::Rng::new(stream_seed(self.params.seed, Stream::WorldShape, 1));
        let a = rng.below(24) as usize;
        let (dx, dy) = crate::forts::DIRS24[a];
        // Mountains scale with the island: a small island has hills, not Alps.
        let mountain_cm = MOUNTAIN_CM * size.min(12_288) / 12_288 * size.min(12_288) / 12_288 * self.settings.relief as i64 / 100;
        // Ridges and hills soften less than the massif as relief falls.
        let rugged = (50 + self.settings.relief as i64 / 2).max(10);
        let land = self.settings.land as i64;
        let massif = (half + dx * size / 7 / 1024, half + dy * size / 7 / 1024, size * 21 / 100);
        for j in 0..self.n {
            for i in 0..self.n {
                let (x, y) = self.sample_m(i, j);
                // Domain warp so the coast and spines are not circular.
                let wx = x + value_noise(seed ^ 11, x, y, 3_000) * (size / 9) / 32_768;
                let wy = y + value_noise(seed ^ 12, x, y, 3_000) * (size / 9) / 32_768;
                // Radial falloff, 0 at centre, 65536 at the edge of the circle.
                let dx = wx - half;
                let dy = wy - half;
                let d2 = (dx * dx + dy * dy) * 65_536 / (half * half).max(1);
                let d = isqrt(d2 * 65_536); // 0..65536 at the rim
                let falloff = (d * d / 65_536).min(90_000); // quadratic
                // Rolling country.
                let base = fbm(seed, wx, wy, 2_400, 5); // ±32768
                // Ridge spines: 1 - |noise|, sharpened.
                let r = 32_768 - value_noise(seed ^ 7, wx, wy, 4_200).abs();
                let ridge = r * r / 32_768 - 12_000;
                let mut h = 6_000 + base * 9_000 / 32_768 + ridge.max(0) * 16_000 / 32_768 * rugged / 100;
                // Hills: a shorter swell that gives reverse slopes and crests
                // to fight over, everywhere but the coastal flats.
                let hills = fbm(seed ^ 31, wx, wy, 850, 3);
                h += hills.max(-8_000) * 2_200 / 32_768 * rugged / 100;
                // The massif: ridged noise inside a warped disc round a centre
                // chosen from the seed, so every island has its mountains.
                let (mx, my, mr) = massif;
                let md2 = ((wx - mx).pow(2) + (wy - my).pow(2)) * 65_536 / (mr * mr).max(1);
                let mask = 65_536 - md2.min(65_536) + fbm(seed ^ 22, wx, wy, 1_800, 2) / 2;
                let m = (mask * 3 / 2).clamp(0, 65_536);
                if m > 0 {
                    let r1 = 32_768 - value_noise(seed ^ 23, wx, wy, 1_900).abs();
                    let r2 = 32_768 - value_noise(seed ^ 24, wx, wy, 700).abs();
                    let r3 = 32_768 - value_noise(seed ^ 25, wx, wy, 260).abs();
                    let ridged = (r1 * r1 / 32_768) * 7 / 10 + (r2 * r2 / 32_768) * 22 / 100 + (r3 * r3 / 32_768) * 8 / 100;
                    let peaks = (ridged - 6_000).max(0) * 32_768 / 26_768;
                    let inland = ((58_000 - d) * 65_536 / 30_000).clamp(0, 65_536);
                    let lift = peaks * mountain_cm / 32_768 * m / 65_536 * m / 65_536 * inland / 65_536;
                    // Foothills: the mask also lifts the ground beneath the peaks.
                    h += lift + m * inland / 65_536 * 9_000 / 65_536 * rugged / 100;
                }
                // A larger island pushes the falloff (and the coast) outward.
                h -= falloff * (14_000 + SEA_OFFSET) / 65_536 * 100 / land;
                // Flatten lowlands a little so coastal plains exist.
                if h > 0 && h < 2_500 {
                    h = h * 3 / 4;
                }
                // Guarantee open sea around the border.
                let edge = x.min(y).min(size - x).min(size - y);
                let margin = size * 7 / 100;
                if edge < margin {
                    let t = edge * 1_000 / margin; // 0 at the border
                    h = h.min(-2_000 + (t * t / 1_000) * 4);
                }
                let k = self.idx(i, j);
                self.height_cm[k] = h as i32;
            }
        }
    }
}
