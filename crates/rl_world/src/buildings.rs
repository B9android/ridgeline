//! Buildings: houses along streets and roads, landmarks, mills, farmsteads
//! and the barracks of the citadel. Every footprint is an oriented rectangle
//! in decimetres; the sim reads them for cover and line of sight, the
//! renderer draws them.

use crate::{BCELL_M, Building, BuildingKind, Farm, FortKind, Ground, World, isqrt, unit1024};
use rl_core::{Rng, Stream, V2, stream_seed};

/// A street's two ends, and whether it is a road (else a town street).
type StreetLine = ((i64, i64), (i64, i64), bool);

/// Builds up a set of footprints and refuses overlaps.
pub(crate) struct Lots {
    n: usize,
    cells: Vec<Vec<u32>>,
    list: Vec<Building>,
}

impl Lots {
    fn new(size_m: i64) -> Lots {
        let n = (size_m / BCELL_M + 1) as usize;
        Lots { n, cells: vec![Vec::new(); n * n], list: Vec::new() }
    }
    fn cells_of(&self, b: &Building) -> impl Iterator<Item = usize> + use<> {
        let r = (b.half_l_dm + b.half_w_dm) as i64 / 10 + 1;
        let (x, y) = (b.x_dm as i64 / 10, b.y_dm as i64 / 10);
        let c = BCELL_M;
        let n = self.n as i64;
        let (i0, i1) = (((x - r) / c).clamp(0, n - 1), ((x + r) / c).clamp(0, n - 1));
        let (j0, j1) = (((y - r) / c).clamp(0, n - 1), ((y + r) / c).clamp(0, n - 1));
        (j0..=j1).flat_map(move |j| (i0..=i1).map(move |i| (j * n + i) as usize))
    }
    fn free(&self, b: &Building) -> bool {
        self.cells_of(b).all(|c| self.cells[c].iter().all(|&o| !overlap(b, &self.list[o as usize])))
    }
    pub(crate) fn add(&mut self, b: Building) -> bool {
        if !self.free(&b) {
            return false;
        }
        let id = self.list.len() as u32;
        let cells: Vec<usize> = self.cells_of(&b).collect();
        for c in cells {
            self.cells[c].push(id);
        }
        self.list.push(b);
        true
    }
}

/// Separating-axis test of two footprints, allowing them to touch.
fn overlap(a: &Building, b: &Building) -> bool {
    let (dx, dy) = ((b.x_dm - a.x_dm) as i64, (b.y_dm - a.y_dm) as i64);
    let axes = [(a.ux, a.uy), (-a.uy, a.ux), (b.ux, b.uy), (-b.uy, b.ux)];
    for (ax, ay) in axes {
        let (ax, ay) = (ax as i64, ay as i64);
        let proj = |o: &Building| {
            let along = ((o.ux as i64 * ax + o.uy as i64 * ay) / 1024).abs();
            let across = ((-o.uy as i64 * ax + o.ux as i64 * ay) / 1024).abs();
            (o.half_l_dm as i64 * along + o.half_w_dm as i64 * across) / 1024
        };
        let d = ((dx * ax + dy * ay) / 1024).abs();
        if d + 3 >= proj(a) + proj(b) {
            return false;
        }
    }
    true
}

pub(crate) struct Spec {
    pub(crate) kind: BuildingKind,
    /// Length, width, eave, ridge in decimetres.
    pub(crate) l: i64,
    pub(crate) w: i64,
    pub(crate) eave: i64,
    pub(crate) ridge: i64,
}
impl World {
    pub(crate) fn make(&self, x: i64, y: i64, u: (i64, i64), s: &Spec, settlement: u16) -> Building {
        Building {
            x_dm: x as i32,
            y_dm: y as i32,
            ux: u.0 as i32,
            uy: u.1 as i32,
            half_l_dm: (s.l / 2) as i32,
            half_w_dm: (s.w / 2) as i32,
            eave_dm: s.eave as i32,
            ridge_dm: s.ridge as i32,
            kind: s.kind,
            settlement,
        }
    }

    /// Ground under all four corners and the centre is buildable and level enough.
    fn lot_ok(&self, b: &Building, allow_town_only: bool) -> bool {
        let (ux, uy) = (b.ux as i64, b.uy as i64);
        let (hl, hw) = (b.half_l_dm as i64, b.half_w_dm as i64);
        let mut lo = i64::MAX;
        let mut hi = i64::MIN;
        for (sl, sw) in [(0, 0), (1, 1), (1, -1), (-1, 1), (-1, -1)] {
            let x = b.x_dm as i64 + (ux * hl * sl - uy * hw * sw) / 1024;
            let y = b.y_dm as i64 + (uy * hl * sl + ux * hw * sw) / 1024;
            let k = self.cell_of(x / 10, y / 10);
            let g = self.ground[k];
            if g.is_water() || matches!(g, Ground::Bridge | Ground::Ford | Ground::Fort | Ground::Rock | Ground::Marsh | Ground::Swamp | Ground::Beach)
            {
                return false;
            }
            if allow_town_only && g != Ground::Town {
                return false;
            }
            let h = self.height_cm[k] as i64;
            lo = lo.min(h);
            hi = hi.max(h);
        }
        hi - lo < 350 && lo > 80
    }

    pub(crate) fn place_buildings(&mut self) {
        let mut rng = Rng::new(stream_seed(self.params.seed, Stream::Settlements, 1));
        let mut lots = Lots::new(self.params.size_m);
        for si in 0..self.settlements.len() {
            self.build_settlement(si, &mut rng, &mut lots);
        }
        self.build_forts(&mut lots);
        self.build_heritage(&mut lots);
        self.build_farms(&mut rng, &mut lots);
        self.buildings = lots.list;
    }

    fn build_settlement(&mut self, si: usize, rng: &mut Rng, lots: &mut Lots) {
        let s = self.settlements[si].clone();
        let (cx, cy): (i64, i64) = (s.pos.x.to_num(), s.pos.y.to_num());
        let core = s.core_m;
        let sid = si as u16;
        // The street plan: roads that pass through, plus a grid in towns.
        let mut lines: Vec<StreetLine> = Vec::new();
        let reach = core * 13 / 10;
        for road in &self.roads {
            for w in road.windows(2) {
                let a = (w[0].x.to_num::<i64>(), w[0].y.to_num::<i64>());
                let b = (w[1].x.to_num::<i64>(), w[1].y.to_num::<i64>());
                let (d2, _) = crate::seg_dist2((cx, cy), a, b);
                if d2 < reach * reach {
                    lines.push((a, b, true));
                }
            }
        }
        // Main axis: the longest road segment through the core, else east-west.
        let axis = lines
            .iter()
            .max_by_key(|(a, b, _)| (a.0 - b.0).pow(2) + (a.1 - b.1).pow(2))
            .map(|(a, b, _)| unit1024(b.0 - a.0, b.1 - a.1))
            .unwrap_or((1024, 0));
        if s.rank == 0 {
            let gap = if s.city { 62 } else { 74 };
            let k = core / gap;
            for (u, v) in [(axis, (-axis.1, axis.0)), ((-axis.1, axis.0), axis)] {
                for o in -k..=k {
                    if o == 0 {
                        continue; // the main road is the axis
                    }
                    let off = o * gap;
                    let half = isqrt((core * core - off * off).max(0));
                    if half < 40 {
                        continue;
                    }
                    let mid = (cx + v.0 * off / 1024, cy + v.1 * off / 1024);
                    let a = (mid.0 - u.0 * half / 1024, mid.1 - u.1 * half / 1024);
                    let b = (mid.0 + u.0 * half / 1024, mid.1 + u.1 * half / 1024);
                    lines.push((a, b, false));
                    self.streets.push(vec![V2::from_int(a.0, a.1), V2::from_int(b.0, b.1)]);
                }
            }
        }
        // Landmarks round the square.
        let square = if s.city { 55 } else { [40i64, 24, 0][s.rank as usize] };
        let perp = (-axis.1, axis.0);
        if s.rank <= 1 {
            let spec = if s.city {
                Spec { kind: BuildingKind::Cathedral, l: 380, w: 170, eave: 150, ridge: 240 }
            } else {
                Spec { kind: BuildingKind::Church, l: 220, w: 100, eave: 85, ridge: 140 }
            };
            // Churches face east, as tradition has it.
            let off = square + spec.w / 20 + 4;
            let (x, y) = (cx + perp.0 * off / 1024, cy + perp.1 * off / 1024);
            let b = self.make(x * 10, y * 10, (1024, 0), &spec, sid);
            if self.lot_ok(&b, false) {
                lots.add(b);
            }
        }
        if s.rank == 0 {
            let spec = Spec { kind: BuildingKind::TownHall, l: 240, w: 130, eave: 120, ridge: 175 };
            let off = square + 10;
            let (x, y) = (cx - perp.0 * off / 1024, cy - perp.1 * off / 1024);
            let b = self.make(x * 10, y * 10, axis, &spec, sid);
            if self.lot_ok(&b, false) {
                lots.add(b);
            }
        }
        // Houses along every line, both sides.
        for &(a, b, is_road) in &lines {
            let len = isqrt((b.0 - a.0).pow(2) + (b.1 - a.1).pow(2));
            if len < 4 {
                continue;
            }
            let d = unit1024(b.0 - a.0, b.1 - a.1);
            let nrm = (-d.1, d.0);
            for side in [-1i64, 1] {
                let mut t = 2i64;
                while t < len {
                    let p = (a.0 + d.0 * t / 1024, a.1 + d.1 * t / 1024);
                    let dc = isqrt((p.0 - cx).pow(2) + (p.1 - cy).pow(2));
                    let inner = dc < core * 55 / 100;
                    let mid = dc < core;
                    let outer = dc < reach;
                    let roll = rng.below(100) as i64;
                    let (front, depth, eave, keep, gap, kind) = if inner {
                        (70 + rng.below(40) as i64, 100 + rng.below(35) as i64, 85 + rng.below(30) as i64, 93, 0, BuildingKind::Townhouse)
                    } else if mid {
                        let k = if s.rank == 0 { BuildingKind::Townhouse } else { BuildingKind::House };
                        (80 + rng.below(50) as i64, 85 + rng.below(30) as i64, 55 + rng.below(25) as i64, 78, 15 + rng.below(40) as i64, k)
                    } else if outer && is_road {
                        (90 + rng.below(50) as i64, 75 + rng.below(25) as i64, 45 + rng.below(15) as i64, 35, 60 + rng.below(120) as i64, BuildingKind::House)
                    } else {
                        t += 12;
                        continue;
                    };
                    let step = front / 10 + gap / 10;
                    if dc >= square && roll < keep {
                        let setback = if is_road { 55 } else { 45 } + rng.below(15) as i64; // dm from the centre line
                        let off = setback + depth / 2;
                        let x = p.0 * 10 + d.0 * (front / 2) / 1024 + nrm.0 * side * off / 1024;
                        let y = p.1 * 10 + d.1 * (front / 2) / 1024 + nrm.1 * side * off / 1024;
                        let ridge = eave + depth * 45 / 100;
                        let spec = Spec { kind, l: front, w: depth, eave, ridge };
                        // Terraces run along the street; cottages may turn their gable to it.
                        let u = if inner || rng.below(3) > 0 { d } else { nrm };
                        let spec = if u == nrm { Spec { l: depth, w: front, ridge: eave + front * 45 / 100, ..spec } } else { spec };
                        let bld = self.make(x, y, u, &spec, sid);
                        if self.lot_ok(&bld, false) {
                            lots.add(bld);
                        }
                    }
                    t += step.max(4);
                }
            }
        }
        // An inn where the main road leaves the village.
        if let Some(&(a, b, _)) = lines.iter().find(|l| l.2) {
            let d = unit1024(b.0 - a.0, b.1 - a.1);
            for side in [1i64, -1] {
                let off = core + 25;
                let (x, y) = (cx + d.0 * off * side / 1024 - d.1 * 14 / 1024, cy + d.1 * off * side / 1024 + d.0 * 14 / 1024);
                let spec = Spec { kind: BuildingKind::Inn, l: 180, w: 110, eave: 70, ridge: 115 };
                let bld = self.make(x * 10, y * 10, d, &spec, sid);
                if self.lot_ok(&bld, false) && lots.add(bld) {
                    break;
                }
            }
        }
        // A watermill on the river bank.
        if s.river {
            let mut best: Option<(i64, i64, i64, (i64, i64))> = None;
            for r in &self.rivers {
                for w in r.pts.windows(2) {
                    let p = w[0];
                    let d2 = (p.x as i64 - cx).pow(2) + (p.y as i64 - cy).pow(2);
                    if d2 < (core * 2).pow(2) && best.is_none_or(|b| d2 < b.2) {
                        let t = unit1024((w[1].x - p.x) as i64, (w[1].y - p.y) as i64);
                        best = Some((p.x as i64, p.y as i64, d2, (t.0, t.1)));
                    }
                }
            }
            if let Some((x, y, _, t)) = best {
                let w = self.river_w[self.cell_of(x, y)] as i64;
                for side in [1i64, -1] {
                    let off = w / 2 + 9;
                    let (mx, my) = (x - t.1 * off * side / 1024, y + t.0 * off * side / 1024);
                    let spec = Spec { kind: BuildingKind::Watermill, l: 140, w: 100, eave: 70, ridge: 120 };
                    let bld = self.make(mx * 10, my * 10, t, &spec, sid);
                    if self.lot_ok(&bld, false) && lots.add(bld) {
                        break;
                    }
                }
            }
        }
        // A windmill on the nearest rise.
        if s.rank <= 1 && !s.city {
            let mut best: Option<(i64, i64, i64)> = None;
            for ring in [260i64, 380, 500] {
                for &(dx, dy) in crate::forts::DIRS24.iter() {
                    let (x, y) = (cx + dx * ring / 1024, cy + dy * ring / 1024);
                    let k = self.cell_of(x, y);
                    if !matches!(self.ground[k], Ground::Field | Ground::Grass | Ground::Pasture | Ground::Heath) {
                        continue;
                    }
                    let h = self.height_cm[k] as i64;
                    if best.is_none_or(|b| h > b.2) {
                        best = Some((x, y, h));
                    }
                }
            }
            if let Some((x, y, _)) = best {
                let spec = Spec { kind: BuildingKind::Windmill, l: 60, w: 60, eave: 110, ridge: 150 };
                let bld = self.make(x * 10, y * 10, (1024, 0), &spec, sid);
                if self.lot_ok(&bld, false) {
                    lots.add(bld);
                }
            }
        }
        // Warehouses on the quay of a port city.
        if s.port && s.rank == 0 {
            for &(dx, dy) in crate::forts::DIRS24.iter() {
                for ring in [core * 7 / 10, core, core * 13 / 10] {
                    let (x, y) = (cx + dx * ring / 1024, cy + dy * ring / 1024);
                    let k = self.cell_of(x + dx * 30 / 1024, y + dy * 30 / 1024);
                    if self.ground[k] == Ground::Sea || self.ground[k] == Ground::Beach {
                        let spec = Spec { kind: BuildingKind::Warehouse, l: 260, w: 120, eave: 95, ridge: 140 };
                        let bld = self.make(x * 10, y * 10, (-dy, dx), &spec, sid);
                        if self.lot_ok(&bld, false) {
                            lots.add(bld);
                        }
                        break;
                    }
                }
            }
        }
    }

    fn build_forts(&mut self, lots: &mut Lots) {
        for f in self.forts.clone() {
            if f.kind != FortKind::Citadel {
                continue;
            }
            let (x, y) = (f.x as i64, f.y as i64);
            for (dx, dy, kind, l, w) in [
                (-30i64, 18i64, BuildingKind::Barracks, 420i64, 110i64),
                (-30, -18, BuildingKind::Barracks, 420, 110),
                (32, 0, BuildingKind::Magazine, 160, 100),
            ] {
                let spec = Spec { kind, l, w, eave: 75, ridge: 120 };
                let bld = self.make((x + dx) * 10, (y + dy) * 10, (1024, 0), &spec, f.settlement.unwrap_or(u16::MAX));
                lots.add(bld);
            }
        }
    }

    /// Lone farmsteads in the farmland between the villages, each with its
    /// own fields and a track (fording small streams) to the nearest road.
    fn build_farms(&mut self, rng: &mut Rng, lots: &mut Lots) {
        let seed = stream_seed(self.params.seed, Stream::WorldDetail, 30);
        let step = 300i64;
        let size = self.params.size_m;
        let want = (self.land_km2() * 3 / 2).max(4) as usize;
        let mut farms = Vec::new();
        let mut gy = step;
        while gy < size - step {
            let mut gx = step;
            while gx < size - step {
                let r = rl_core::mix64(seed ^ (gx as u64) << 24 ^ gy as u64);
                let (x, y) = (gx + (r & 0xff) as i64 - 128, gy + ((r >> 8) & 0xff) as i64 - 128);
                gx += step;
                if farms.len() >= want || (r >> 16) % 100 >= 55 {
                    continue;
                }
                let k = self.cell_of(x, y);
                if !matches!(self.ground[k], Ground::Field | Ground::Pasture | Ground::Grass) || self.height_cm[k] > 26_000 {
                    continue;
                }
                // Out of the villages, but in reach of one.
                let near = self
                    .settlements
                    .iter()
                    .enumerate()
                    .map(|(i, s)| {
                        let d = isqrt((s.pos.x.to_num::<i64>() - x).pow(2) + (s.pos.y.to_num::<i64>() - y).pow(2));
                        (d - s.core_m, i)
                    })
                    .min();
                let Some((edge, si)) = near else { continue };
                if !(200..2_100).contains(&edge) {
                    continue;
                }
                // The nearest road, for a track.
                let mut best: Option<(i64, i64, i64)> = None;
                for road in &self.roads {
                    for p in road {
                        let (px, py) = (p.x.to_num::<i64>(), p.y.to_num::<i64>());
                        let d2 = (px - x).pow(2) + (py - y).pow(2);
                        if best.is_none_or(|b| d2 < b.2) {
                            best = Some((px, py, d2));
                        }
                    }
                }
                let Some((rx, ry, d2)) = best else { continue };
                if d2 > 1_100i64.pow(2) || !self.track_ok((x, y), (rx, ry)) {
                    continue;
                }
                let u = match (r >> 24) % 4 {
                    0 => (1024, 0),
                    1 => (0, 1024),
                    _ => unit1024(rx - x, ry - y),
                };
                let house = Spec { kind: BuildingKind::Farmhouse, l: 150 + rng.below(40) as i64, w: 85, eave: 55, ridge: 100 };
                let barn = Spec { kind: BuildingKind::Barn, l: 220 + rng.below(60) as i64, w: 110, eave: 60, ridge: 125 };
                let hb = self.make(x * 10, y * 10, u, &house, u16::MAX);
                let bx = x * 10 + (-u.1 * 160 + u.0 * 40) / 1024;
                let by = y * 10 + (u.0 * 160 + u.1 * 40) / 1024;
                let bb = self.make(bx, by, (-u.1, u.0), &barn, u16::MAX);
                if !self.lot_ok(&hb, false) || !self.lot_ok(&bb, false) || !lots.free(&hb) {
                    continue;
                }
                lots.add(hb);
                lots.add(bb);
                farms.push(Farm { x: x as i32, y: y as i32, settlement: si as u16 });
                let path = [(x, y), (rx, ry)];
                self.paint_path(&path, 1);
                self.tracks.push(vec![V2::from_int(x, y), V2::from_int(rx, ry)]);
                // Its own fields round about.
                let fseed = stream_seed(self.params.seed, Stream::WorldDetail, 2);
                let sp = self.params.spacing_m;
                let rr = 170 + (r >> 40) as i64 % 90;
                for j in ((y - rr) / sp).max(0)..=((y + rr) / sp).min(self.n as i64 - 1) {
                    for i in ((x - rr) / sp).max(0)..=((x + rr) / sp).min(self.n as i64 - 1) {
                        let (px, py) = (i * sp, j * sp);
                        let k = self.idx(i as usize, j as usize);
                        if (px - x).pow(2) + (py - y).pow(2) < rr * rr && matches!(self.ground[k], Ground::Grass | Ground::Heath | Ground::Forest) {
                            self.ground[k] = self.farm_cover(fseed, px, py, 0, self.wet[k] as i64, self.slope_permille(i as usize, j as usize));
                        }
                    }
                }
            }
            gy += step;
        }
        self.farms = farms;
    }

    /// A straight track may cross brooks and streams, not lakes, the sea or crags.
    fn track_ok(&self, a: (i64, i64), b: (i64, i64)) -> bool {
        let sp = self.params.spacing_m;
        let steps = ((b.0 - a.0).abs().max((b.1 - a.1).abs()) / sp).max(1);
        let mut wet = 0;
        for s in 0..=steps {
            let k = self.cell_of(a.0 + (b.0 - a.0) * s / steps, a.1 + (b.1 - a.1) * s / steps);
            match self.ground[k] {
                Ground::Sea | Ground::Lake | Ground::Rock | Ground::Fort | Ground::Marsh | Ground::Swamp => return false,
                Ground::River => {
                    wet += 1;
                    if self.river_w[k] > 22 {
                        return false;
                    }
                }
                _ => {}
            }
        }
        wet <= 3
    }

    /// Pack the footprints into a 64 m grid for the sim's queries.
    pub(crate) fn index_buildings(&mut self) {
        let mut lots = Lots::new(self.params.size_m);
        // Re-insert without overlap checks: they were checked when placed.
        for (id, b) in self.buildings.iter().enumerate() {
            let cells: Vec<usize> = lots.cells_of(b).collect();
            for c in cells {
                lots.cells[c].push(id as u32);
            }
        }
        self.bgrid_n = lots.n;
        self.bgrid_start = Vec::with_capacity(lots.n * lots.n + 1);
        self.bgrid_ids.clear();
        for c in &lots.cells {
            self.bgrid_start.push(self.bgrid_ids.len() as u32);
            self.bgrid_ids.extend_from_slice(c);
        }
        self.bgrid_start.push(self.bgrid_ids.len() as u32);
    }
}
