//! What history left standing in the country: the roofless walls of
//! deserted villages, castle keeps on their hills (some still held, most in
//! ruin), abbeys and their cloisters, pit heads and quarries, and a
//! lighthouse on the point by the capital's harbour. They are ordinary
//! building footprints, so the sim reads them for cover and sight like any
//! house.

use crate::buildings::{Lots, Spec};
use crate::history::{SiteKind, SiteState};
use crate::{Building, BuildingKind, Ground, HarbourKind, World, unit1024};
use rl_core::{Rng, Stream, stream_seed};

impl World {
    pub(crate) fn build_heritage(&mut self, lots: &mut Lots) {
        let mut rng = Rng::new(stream_seed(self.params.seed, Stream::Settlements, 30));
        let sites = self.history.sites.clone();
        for s in &sites {
            let (x, y) = (s.x as i64, s.y as i64);
            match (s.kind, s.state) {
                (SiteKind::Settlement, SiteState::Ruined) => {
                    // A church if it was ever a large village, then house walls.
                    if s.peak_pop > 600 {
                        self.put(lots, &mut rng, x, y, 0, Spec { kind: BuildingKind::Ruin, l: 200, w: 90, eave: 70, ridge: 70 }, 4);
                    }
                    let houses = (s.peak_pop as i64 / 60).clamp(3, 14);
                    for _ in 0..houses {
                        let l = 70 + rng.below(50) as i64;
                        let eave = 18 + rng.below(25) as i64;
                        let w = 50 + rng.below(20) as i64;
                        self.put(lots, &mut rng, x, y, 25 + s.peak_pop as i64 / 20, Spec { kind: BuildingKind::Ruin, l, w, eave, ridge: eave }, 6);
                    }
                }
                (SiteKind::Castle, state) => {
                    let ruined = state == SiteState::Ruined;
                    let keep = if ruined {
                        Spec { kind: BuildingKind::Keep, l: 130, w: 120, eave: 110 + rng.below(50) as i64, ridge: 0 }
                    } else {
                        Spec { kind: BuildingKind::Keep, l: 140, w: 130, eave: 170, ridge: 210 }
                    };
                    self.put_rough(lots, &mut rng, x, y, 0, keep, 6);
                    // The curtain wall: eight stretches round a bailey.
                    for a in 0..8i64 {
                        if ruined && rng.below(3) == 0 {
                            continue; // a breach
                        }
                        let (dx, dy) = crate::forts::DIRS24[(a * 3) as usize];
                        let r = 26;
                        let (cx, cy) = (x + dx * r / 1024, y + dy * r / 1024);
                        let u = (-dy, dx);
                        let eave = if ruined { 30 + rng.below(40) as i64 } else { 75 };
                        let b = self.make(cx * 10, cy * 10, u, &Spec { kind: if ruined { BuildingKind::Ruin } else { BuildingKind::Keep }, l: 200, w: 18, eave, ridge: eave }, u16::MAX);
                        if self.rough_ok(&b) {
                            lots.add(b);
                        }
                    }
                }
                (SiteKind::Abbey, state) => {
                    let ruined = state == SiteState::Ruined;
                    let (church, range) = if ruined {
                        (Spec { kind: BuildingKind::Ruin, l: 300, w: 110, eave: 95, ridge: 95 }, BuildingKind::Ruin)
                    } else {
                        (Spec { kind: BuildingKind::Church, l: 300, w: 110, eave: 100, ridge: 160 }, BuildingKind::Cloister)
                    };
                    let u = (1024, 0);
                    let b = self.make(x * 10, y * 10, u, &church, u16::MAX);
                    if self.rough_ok(&b) && lots.add(b) {
                        // Three ranges round the cloister garth, south of the church.
                        let e = if ruined { 45 } else { 60 };
                        for (ox, oy, ux, uy, l) in [(0i64, -22i64, 1024i64, 0i64, 300i64), (-14, -36, 0, 1024, 220), (14, -36, 0, 1024, 220)] {
                            let b = self.make(x * 10 + ox * 10, y * 10 + oy * 10, (ux, uy), &Spec { kind: range, l, w: 60, eave: e, ridge: if ruined { e } else { e + 35 } }, u16::MAX);
                            if self.rough_ok(&b) {
                                lots.add(b);
                            }
                        }
                    }
                }
                _ => {}
            }
            // Pit heads and quarries, worked or abandoned.
            if let Some(d) = s.mine {
                let dep = self.deposits[d as usize];
                let failed = s.mine_failed || s.state == SiteState::Ruined;
                let spec = Spec { kind: if failed { BuildingKind::Ruin } else { BuildingKind::MineHead }, l: 90, w: 60, eave: 45, ridge: if failed { 45 } else { 75 } };
                self.put_rough(lots, &mut rng, dep.x as i64, dep.y as i64, 30, spec, 8);
            }
        }
        // The lighthouse: on the shore by the capital's harbour.
        if let Some(h) = self.harbours.iter().find(|h| h.kind == HarbourKind::Port) {
            let (sx, sy) = (h.sx as i64, h.sy as i64);
            let (dx, dy) = (h.dx as i64, h.dy as i64);
            // Walk along the shore away from the quay to a dry spot.
            for k in 1..12i64 {
                for side in [-1i64, 1] {
                    let (px, py) = (sx + side * (-dy) * k * 12 / 1024 - dx * 8 / 1024, sy + side * dx * k * 12 / 1024 - dy * 8 / 1024);
                    let b = self.make(px * 10, py * 10, (1024, 0), &Spec { kind: BuildingKind::Lighthouse, l: 60, w: 60, eave: 220, ridge: 260 }, u16::MAX);
                    if self.rough_ok(&b) && lots.add(b) {
                        return;
                    }
                }
            }
        }
    }

    /// Place a footprint near (x, y), trying a few spots `spread` metres out.
    fn put(&self, lots: &mut Lots, rng: &mut Rng, x: i64, y: i64, spread: i64, spec: Spec, tries: u32) -> bool {
        self.put_with(lots, rng, x, y, spread, spec, tries, false)
    }
    fn put_rough(&self, lots: &mut Lots, rng: &mut Rng, x: i64, y: i64, spread: i64, spec: Spec, tries: u32) -> bool {
        self.put_with(lots, rng, x, y, spread, spec, tries, true)
    }
    #[allow(clippy::too_many_arguments)]
    fn put_with(&self, lots: &mut Lots, rng: &mut Rng, x: i64, y: i64, spread: i64, spec: Spec, tries: u32, rough: bool) -> bool {
        for t in 0..tries {
            let (ox, oy) = if t == 0 && spread == 0 {
                (0, 0)
            } else {
                let s = spread.max(10);
                (rng.below(2 * s as u64 + 1) as i64 - s, rng.below(2 * s as u64 + 1) as i64 - s)
            };
            let u = unit1024(rng.below(200) as i64 - 100, rng.below(200) as i64 - 100);
            let b = self.make((x + ox) * 10, (y + oy) * 10, u, &spec, u16::MAX);
            let ok = if rough { self.rough_ok(&b) } else { self.ruin_ok(&b) };
            if ok && lots.add(b) {
                return true;
            }
        }
        false
    }

    /// Dry land under the corners, any cover but water and works; a ruin may
    /// stand in a field that has grown over it.
    fn ruin_ok(&self, b: &Building) -> bool {
        self.corners_ok(b, 260, |g| !matches!(g, Ground::Rock | Ground::Marsh | Ground::Swamp | Ground::Beach))
    }

    /// As `ruin_ok`, but crags and steeper ground are fine: castles want them.
    fn rough_ok(&self, b: &Building) -> bool {
        self.corners_ok(b, 700, |g| !matches!(g, Ground::Marsh | Ground::Swamp))
    }

    fn corners_ok(&self, b: &Building, max_rise_cm: i64, ok: impl Fn(Ground) -> bool) -> bool {
        let (ux, uy) = (b.ux as i64, b.uy as i64);
        let (hl, hw) = (b.half_l_dm as i64, b.half_w_dm as i64);
        let (mut lo, mut hi) = (i64::MAX, i64::MIN);
        for (sl, sw) in [(0, 0), (1, 1), (1, -1), (-1, 1), (-1, -1)] {
            let x = b.x_dm as i64 + (ux * hl * sl - uy * hw * sw) / 1024;
            let y = b.y_dm as i64 + (uy * hl * sl + ux * hw * sw) / 1024;
            let k = self.cell_of(x / 10, y / 10);
            let g = self.ground[k];
            if g.is_water() || matches!(g, Ground::Bridge | Ground::Ford | Ground::Fort | Ground::Road | Ground::Town) || !ok(g) {
                return false;
            }
            let h = self.height_cm[k] as i64;
            lo = lo.min(h);
            hi = hi.max(h);
        }
        hi - lo < max_rise_cm && lo > 80
    }
}
