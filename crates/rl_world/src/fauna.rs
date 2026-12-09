//! Stock on the pastures and game in the woods. The herds are drawn by the
//! renderer; the forage they stand for is in `World::forage_percent`.

use crate::{Ground, Herd, HerdKind, World};
use rl_core::{Stream, mix64, stream_seed};

impl World {
    pub(crate) fn place_fauna(&mut self) {
        let seed = stream_seed(self.params.seed, Stream::WorldDetail, 40);
        let step = 112i64;
        let size = self.params.size_m;
        let cap = (self.land_km2() * 12).clamp(40, 4_000) as usize;
        let mut herds = Vec::new();
        let mut y = step / 2;
        while y < size {
            let mut x = step / 2;
            while x < size {
                let r = mix64(seed ^ (x as u64).wrapping_mul(0x9E37_79B9) ^ (y as u64).wrapping_mul(0xC2B2_AE35));
                let (px, py) = (x + (r & 0x3f) as i64 - 32, y + ((r >> 8) & 0x3f) as i64 - 32);
                x += step;
                if herds.len() >= cap {
                    continue;
                }
                let k = self.cell_of(px, py);
                let roll = (r >> 16) % 1000;
                let slope = self.slope_permille(k % self.n, k / self.n);
                let kind = match self.ground[k] {
                    Ground::Pasture if roll < 260 => {
                        if slope > 120 || self.height_cm[k] > 18_000 {
                            HerdKind::Sheep
                        } else if roll < 40 {
                            HerdKind::Horses
                        } else {
                            HerdKind::Cattle
                        }
                    }
                    Ground::Heath | Ground::Alpine if roll < 90 => HerdKind::Sheep,
                    Ground::Forest if roll < 25 => HerdKind::Deer,
                    Ground::Grass if roll < 20 => HerdKind::Deer,
                    _ => continue,
                };
                let count = match kind {
                    HerdKind::Cattle => 6 + (r >> 32) % 14,
                    HerdKind::Sheep => 14 + (r >> 32) % 30,
                    HerdKind::Horses => 3 + (r >> 32) % 6,
                    HerdKind::Deer => 3 + (r >> 32) % 7,
                } as u8;
                herds.push(Herd { x: px as i32, y: py as i32, kind, count });
            }
            y += step;
        }
        self.herds = herds;
    }
}
