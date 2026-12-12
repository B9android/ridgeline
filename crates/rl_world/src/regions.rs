//! Regions and named places. The island is divided three ways, each a map
//! layer of its own:
//!
//! - **political**: provinces, each the country round a chartered town,
//!   named in the tongue of the people who hold it ("the County of
//!   Lykopolis", "the March of Brezec");
//! - **physical**: mountains, hills, downs, vales, fens and shores, named as
//!   their people name them ("the Thalene Fells", "the Vale of Myrida");
//! - **climate**: zones of warmth and rain ("the wet windward hills", "the
//!   rain shadow"), from the climate model.
//!
//! And the named features a traveller would be told of: peaks, rivers,
//! lakes, headlands and bays, islets, forests and mosses, waterfalls, caves,
//! standing stones, holy wells, old bridges and the fields of the island's
//! battles. Every name is deterministic from the seed and the settings.

use crate::geology::dist_m;
use crate::history::{EventKind, SiteKind};
use crate::names;
use crate::{Biome, Ground, Rock, World, isqrt};
use rl_core::{Rng, Stream, stream_seed};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum RegionKind {
    Political,
    Physical,
    Climate,
}

#[derive(Clone, Debug)]
pub struct Region {
    pub name: String,
    pub kind: RegionKind,
    /// What sort of region: "county", "march", "mountains", "vale", "rain shadow"...
    pub sub: &'static str,
    /// Centroid, metres.
    pub cx: i32,
    pub cy: i32,
    /// Area, km² (rounded).
    pub km2: i32,
    /// The people who hold it (political) or whose names it bears.
    pub people: u8,
    /// Political: the seat (index into `World::settlements`).
    pub seat: Option<u16>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum FeatureKind {
    Peak,
    River,
    Lake,
    Cape,
    Bay,
    Islet,
    Forest,
    Moss,
    Waterfall,
    Cave,
    Stones,
    Well,
    OldBridge,
    Battlefield,
}

impl FeatureKind {
    pub fn name(self) -> &'static str {
        match self {
            FeatureKind::Peak => "peak",
            FeatureKind::River => "river",
            FeatureKind::Lake => "lake",
            FeatureKind::Cape => "headland",
            FeatureKind::Bay => "bay",
            FeatureKind::Islet => "islet",
            FeatureKind::Forest => "forest",
            FeatureKind::Moss => "moss",
            FeatureKind::Waterfall => "waterfall",
            FeatureKind::Cave => "cave",
            FeatureKind::Stones => "standing stones",
            FeatureKind::Well => "holy well",
            FeatureKind::OldBridge => "old bridge",
            FeatureKind::Battlefield => "battlefield",
        }
    }
    /// Features that stand as objects on the ground (landmarks).
    pub fn is_landmark(self) -> bool {
        matches!(self, FeatureKind::Peak | FeatureKind::Waterfall | FeatureKind::Cave | FeatureKind::Stones | FeatureKind::Well | FeatureKind::OldBridge | FeatureKind::Battlefield)
    }
}

#[derive(Clone, Debug)]
pub struct Feature {
    pub name: String,
    pub kind: FeatureKind,
    /// Where to letter it or stand at it, metres.
    pub x: i32,
    pub y: i32,
    /// Rough extent (radius), metres.
    pub size_m: i32,
    /// Height in cm (peaks, falls), year (battles, bridges, wells), or the
    /// river or lake index.
    pub value: i32,
    /// A line for a tooltip.
    pub note: String,
}

/// Coarse cell for the region layers, metres.
pub const REGION_CELL_M: i64 = 128;

impl World {
    pub(crate) fn regions(&mut self) {
        let mut rng = Rng::new(stream_seed(self.params.seed, Stream::Settlements, 40));
        let mut used: Vec<String> = self.settlements.iter().map(|s| s.name.clone()).collect();
        self.provinces(&mut rng, &mut used);
        self.landscapes(&mut rng, &mut used);
        self.features(&mut rng, &mut used);
    }

    fn rn(&self) -> usize {
        (self.params.size_m / REGION_CELL_M) as usize + 1
    }

    /// Tongue of the place nearest a point (or the rulers').
    fn tongue_at(&self, x: i64, y: i64) -> (usize, u8) {
        let p = self
            .settlements
            .iter()
            .min_by_key(|s| dist_m((s.pos.x.to_num(), s.pos.y.to_num()), (x, y)))
            .map(|s| s.people)
            .or(self.history.rulers)
            .unwrap_or(0);
        let lang = self.history.peoples.get(p as usize).map_or(0, |q| q.lang as usize);
        (lang, p)
    }

    /// A fresh name near a point: the nearest place's own name (if close
    /// enough and not yet used for this kind), else a new one in its tongue.
    fn local_name(&self, rng: &mut Rng, used: &mut Vec<String>, x: i64, y: i64) -> String {
        let (lang, _) = self.tongue_at(x, y);
        for _ in 0..30 {
            let n = names::place(rng, lang);
            if !used.contains(&n) {
                used.push(n.clone());
                return n;
            }
        }
        format!("{}{}", names::place(rng, lang), used.len())
    }

    fn provinces(&mut self, rng: &mut Rng, _used: &mut [String]) {
        let rn = self.rn();
        let seats: Vec<usize> = (0..self.settlements.len()).filter(|&i| self.settlements[i].rank == 0).collect();
        let mut ids = vec![0u8; rn * rn];
        let mut cells = vec![0i64; seats.len()];
        let seed = stream_seed(self.params.seed, Stream::Settlements, 41);
        for j in 0..rn {
            for i in 0..rn {
                let (x, y) = (i as i64 * REGION_CELL_M, j as i64 * REGION_CELL_M);
                if self.height_cm[self.cell_of(x, y)] <= 0 {
                    continue;
                }
                // Borders wander along the noise rather than ruled lines.
                let wx = x + crate::noise::value_noise(seed, x, y, 1_400) * 600 / 32_768;
                let wy = y + crate::noise::value_noise(seed ^ 1, x, y, 1_400) * 600 / 32_768;
                let best = seats.iter().enumerate().min_by_key(|&(_, &s)| {
                    let t = &self.settlements[s];
                    // The capital's writ runs further.
                    let d = dist_m((t.pos.x.to_num(), t.pos.y.to_num()), (wx, wy));
                    if t.city { d * 3 / 4 } else { d }
                });
                if let Some((k, _)) = best {
                    ids[j * rn + i] = k as u8 + 1;
                    cells[k] += 1;
                }
            }
        }
        let cell_km2 = REGION_CELL_M * REGION_CELL_M;
        for (k, &s) in seats.iter().enumerate() {
            let t = &self.settlements[s];
            let people = t.people;
            let castles = self.history.sites.iter().any(|c| c.kind == SiteKind::Castle && dist_m((c.x as i64, c.y as i64), (t.pos.x.to_num(), t.pos.y.to_num())) < 4_000);
            let (sub, name) = if t.city {
                ("duchy", format!("the Duchy of {}", t.name))
            } else if castles {
                ("march", format!("the March of {}", t.name))
            } else {
                match rng.below(3) {
                    0 => ("county", format!("the County of {}", t.name)),
                    1 => ("hundred", format!("the {} Hundred", t.name)),
                    _ => ("bailiwick", format!("the Bailiwick of {}", t.name)),
                }
            };
            let (cx, cy) = (t.pos.x.to_num::<i64>(), t.pos.y.to_num::<i64>());
            self.regions.push(Region {
                name,
                kind: RegionKind::Political,
                sub,
                cx: cx as i32,
                cy: cy as i32,
                km2: (cells[k] * cell_km2 / 1_000_000) as i32,
                people,
                seat: Some(s as u16),
            });
        }
        // Ids index `regions` + 1.
        self.province_id = ids;
    }

    /// Physical and climate regions: connected areas of one landform or one
    /// climate on the coarse grid.
    fn landscapes(&mut self, rng: &mut Rng, used: &mut Vec<String>) {
        let rn = self.rn();
        let mean_rain = self.climate.mean_rain_mm.max(1) as i64;
        let mut land = vec![u8::MAX; rn * rn];
        let mut clim = vec![u8::MAX; rn * rn];
        // Distance to the sea, coarse, by a few sweeps.
        let mut coast = vec![i64::MAX / 4; rn * rn];
        for j in 0..rn {
            for i in 0..rn {
                let k = self.cell_of(i as i64 * REGION_CELL_M, j as i64 * REGION_CELL_M);
                if self.height_cm[k] <= 0 {
                    coast[j * rn + i] = 0;
                }
            }
        }
        for _ in 0..2 {
            for j in 0..rn {
                for i in 0..rn {
                    let k = j * rn + i;
                    if i > 0 {
                        coast[k] = coast[k].min(coast[k - 1] + 1);
                    }
                    if j > 0 {
                        coast[k] = coast[k].min(coast[k - rn] + 1);
                    }
                }
            }
            for j in (0..rn).rev() {
                for i in (0..rn).rev() {
                    let k = j * rn + i;
                    if i + 1 < rn {
                        coast[k] = coast[k].min(coast[k + 1] + 1);
                    }
                    if j + 1 < rn {
                        coast[k] = coast[k].min(coast[k + rn] + 1);
                    }
                }
            }
        }
        for j in 0..rn {
            for i in 0..rn {
                let k = self.cell_of(i as i64 * REGION_CELL_M, j as i64 * REGION_CELL_M);
                let h = self.height_cm[k] as i64;
                if h <= 0 {
                    continue;
                }
                let g = self.ground[k];
                let rock = self.rock_at_k(k);
                let c = j * rn + i;
                land[c] = if h > 32_000 || matches!(g, Ground::Alpine) {
                    0 // mountains
                } else if h > 13_000 {
                    if rock == Rock::Chalk || rock == Rock::Limestone { 2 } else { 1 } // downs / hills
                } else if (self.wet[k] > 165 && h < 6_000) || matches!(g, Ground::Marsh | Ground::Swamp) {
                    4 // fens
                } else if coast[c] <= 4 && h < 3_000 {
                    5 // shore
                } else {
                    3 // vale
                };
                let t = self.temp_c10[k] as i64;
                let r = self.rain_mm[k] as i64 * 100 / mean_rain;
                let tb = if t < 40 { 0 } else if t < 80 { 1 } else { 2 };
                let rb = if r < 85 { 0 } else if r > 118 { 2 } else { 1 };
                clim[c] = (tb * 3 + rb) as u8;
            }
        }
        let land_subs = ["mountains", "hills", "downs", "vale", "fens", "shore"];
        let clim_subs = ["dry heights", "high country", "wet heights", "dry uplands", "cool uplands", "wet uplands", "rain shadow", "mild lowland", "wet windward"];
        let comps = components(&land, rn, 110);
        let mut id_land = vec![0u16; rn * rn];
        for (cls, cells) in comps {
            let (cx, cy) = centroid(&cells, rn);
            let root = self.local_name(rng, used, cx, cy);
            let (_, people) = self.tongue_at(cx, cy);
            let cold = self.temp_c10[self.cell_of(cx, cy)] < 60;
            let name = match cls {
                0 => {
                    if cold {
                        format!("the {root} Fells")
                    } else {
                        format!("the {root} Mountains")
                    }
                }
                1 => format!("the {root} Hills"),
                2 => {
                    if rng.below(2) == 0 {
                        format!("the {root} Downs")
                    } else {
                        format!("the {root} Wolds")
                    }
                }
                3 => format!("the Vale of {root}"),
                4 => {
                    if rng.below(2) == 0 {
                        format!("the {root} Fens")
                    } else {
                        format!("the {root} Levels")
                    }
                }
                _ => format!("the {root} Shore"),
            };
            self.regions.push(Region {
                name,
                kind: RegionKind::Physical,
                sub: land_subs[cls as usize],
                cx: cx as i32,
                cy: cy as i32,
                km2: (cells.len() as i64 * REGION_CELL_M * REGION_CELL_M / 1_000_000) as i32,
                people,
                seat: None,
            });
            let id = self.regions.len() as u16;
            for &c in &cells {
                id_land[c] = id;
            }
        }
        let comps = components(&clim, rn, 110);
        let mut id_clim = vec![0u16; rn * rn];
        for (cls, cells) in comps {
            let (cx, cy) = centroid(&cells, rn);
            let (_, people) = self.tongue_at(cx, cy);
            // Climate zones take the name of the landform they lie in.
            let near = id_land[(cy / REGION_CELL_M) as usize * rn + (cx / REGION_CELL_M) as usize];
            let place = if near > 0 { self.regions[near as usize - 1].name.clone() } else { "the island".to_string() };
            let sub = clim_subs[cls as usize];
            let name = match cls {
                6 => format!("the rain shadow of {place}"),
                8 => format!("the wet windward side of {place}"),
                0..=2 => format!("the {sub} of {place}"),
                _ => format!("the {sub} of {place}"),
            };
            // Two zones of one kind in one landform: name the second by its town.
            let name = if self.regions.iter().any(|r| r.name == name) {
                let town = self.settlements.iter().min_by_key(|s| dist_m((s.pos.x.to_num(), s.pos.y.to_num()), (cx, cy))).map(|s| s.name.clone()).unwrap_or_default();
                format!("the {sub} about {town}")
            } else {
                name
            };
            self.regions.push(Region {
                name,
                kind: RegionKind::Climate,
                sub,
                cx: cx as i32,
                cy: cy as i32,
                km2: (cells.len() as i64 * REGION_CELL_M * REGION_CELL_M / 1_000_000) as i32,
                people,
                seat: None,
            });
            let id = self.regions.len() as u16;
            for &c in &cells {
                id_clim[c] = id;
            }
        }
        self.landform_id = id_land;
        self.climate_id = id_clim;
    }

    fn features(&mut self, rng: &mut Rng, used: &mut Vec<String>) {
        let mut out: Vec<Feature> = Vec::new();
        let sp = self.params.spacing_m;
        let n = self.n;
        // Peaks: the highest point within 900 m, over 150 m.
        let step = (192 / sp).max(1) as usize;
        let mut peaks: Vec<(i64, i64, i64)> = Vec::new();
        for j in (step..n - step).step_by(step) {
            for i in (step..n - step).step_by(step) {
                if (self.height_cm[self.idx(i, j)] as i64) < 15_000 {
                    continue;
                }
                // Climb to the summit.
                let (mut i, mut j) = (i, j);
                loop {
                    let up = self.neighbours(i, j).max_by_key(|&(a, b)| (self.height_cm[self.idx(a, b)], a, b)).unwrap();
                    if self.height_cm[self.idx(up.0, up.1)] <= self.height_cm[self.idx(i, j)] {
                        break;
                    }
                    (i, j) = up;
                }
                let h = self.height_cm[self.idx(i, j)] as i64;
                let (x, y) = self.sample_m(i, j);
                if peaks.iter().any(|p| (p.1, p.2) == (x, y)) {
                    continue;
                }
                let r = 900 / sp;
                let mut top = true;
                'scan: for dj in (-r..=r).step_by(3) {
                    for di in (-r..=r).step_by(3) {
                        let (a, b) = (i as i64 + di, j as i64 + dj);
                        if a >= 0 && b >= 0 && a < n as i64 && b < n as i64 && (self.height_cm[self.idx(a as usize, b as usize)] as i64) > h {
                            top = false;
                            break 'scan;
                        }
                    }
                }
                if top {
                    peaks.push((h, x, y));
                }
            }
        }
        peaks.sort_by_key(|p| std::cmp::Reverse(p.0));
        let mut kept: Vec<(i64, i64, i64)> = Vec::new();
        for p in peaks {
            if kept.len() >= (self.params.size_m / 1_200) as usize || kept.iter().any(|k| dist_m((k.1, k.2), (p.1, p.2)) < 1_500) {
                continue;
            }
            kept.push(p);
        }
        for (h, x, y) in kept {
            let root = self.local_name(rng, used, x, y);
            let rock = self.rock_at_m(x, y);
            let name = match rock {
                Rock::Granite => format!("{root} Tor"),
                Rock::Slate | Rock::Basalt => {
                    if h > 50_000 {
                        format!("Mount {root}")
                    } else {
                        format!("{root} Fell")
                    }
                }
                Rock::Limestone => format!("{root} Scar"),
                Rock::Chalk => format!("{root} Beacon"),
                _ => {
                    if h > 45_000 {
                        format!("Mount {root}")
                    } else {
                        format!("{root} Hill")
                    }
                }
            };
            out.push(Feature { name, kind: FeatureKind::Peak, x: x as i32, y: y as i32, size_m: 600, value: h as i32, note: format!("{} m, {}", h / 100, rock.name()) });
        }
        // Rivers: the longest, named at the middle of their course.
        let mut rivers: Vec<(usize, usize)> = self.rivers.iter().enumerate().map(|(i, r)| (r.pts.len(), i)).collect();
        rivers.sort_by_key(|r| (std::cmp::Reverse(r.0), r.1));
        for &(len, ri) in rivers.iter().take((self.params.size_m / 1_100) as usize) {
            if len < 30 {
                break;
            }
            let r = &self.rivers[ri];
            let mid = r.pts[r.pts.len() / 2];
            let widest = r.pts.iter().map(|p| p.w).max().unwrap_or(0);
            let root = self.local_name(rng, used, mid.x as i64, mid.y as i64);
            let name = if widest >= 30 {
                format!("the River {root}")
            } else if widest >= 14 {
                format!("the {root} Water")
            } else {
                format!("the {root} Beck")
            };
            let km = r.pts.windows(2).map(|w| isqrt(((w[1].x - w[0].x) as i64).pow(2) + ((w[1].y - w[0].y) as i64).pow(2))).sum::<i64>() / 1_000;
            out.push(Feature { name, kind: FeatureKind::River, x: mid.x, y: mid.y, size_m: (km * 500) as i32, value: ri as i32, note: format!("{km} km, up to {widest} m wide") });
        }
        // Lakes.
        for li in 0..self.lakes.len() {
            let l = self.lakes[li];
            let root = self.local_name(rng, used, l.cx as i64, l.cy as i64);
            let ha = l.cells as i64 * sp * sp / 10_000;
            let name = if l.level_cm > 30_000 {
                format!("{root} Tarn")
            } else if ha > 60 {
                format!("Lake {root}")
            } else {
                format!("{root} Mere")
            };
            out.push(Feature { name, kind: FeatureKind::Lake, x: l.cx, y: l.cy, size_m: isqrt(l.cells as i64 * sp * sp) as i32 / 2, value: li as i32, note: format!("{ha} ha") });
        }
        // Headlands and bays: how much sea lies within 500 m of a coast point.
        let cs = 128i64;
        let mut capes: Vec<(i64, i64, i64)> = Vec::new();
        let mut bays: Vec<(i64, i64, i64)> = Vec::new();
        let size = self.params.size_m;
        let mut y = cs * 4;
        while y < size - cs * 4 {
            let mut x = cs * 4;
            while x < size - cs * 4 {
                let here = self.height_cm[self.cell_of(x, y)] > 0;
                let edge = [(cs, 0), (-cs, 0), (0, cs), (0, -cs)].iter().any(|&(dx, dy)| (self.height_cm[self.cell_of(x + dx, y + dy)] > 0) != here);
                if edge {
                    let mut sea = 0;
                    let mut tot = 0;
                    for k in 0..24 {
                        let (dx, dy) = crate::forts::DIRS24[k];
                        for r in [250i64, 500] {
                            tot += 1;
                            sea += (self.height_cm[self.cell_of(x + dx * r / 1024, y + dy * r / 1024)] <= 0) as i64;
                        }
                    }
                    let share = sea * 100 / tot;
                    if here && share > 68 {
                        capes.push((share, x, y));
                    } else if !here && share < 42 {
                        bays.push((100 - share, x, y));
                    }
                }
                x += cs;
            }
            y += cs;
        }
        for (list, kind) in [(&mut capes, FeatureKind::Cape), (&mut bays, FeatureKind::Bay)] {
            list.sort_by_key(|c| (std::cmp::Reverse(c.0), c.2, c.1));
            let mut kept: Vec<(i64, i64)> = Vec::new();
            for &(_, x, y) in list.iter() {
                if kept.len() >= (size / 2_000).max(2) as usize || kept.iter().any(|&k| dist_m(k, (x, y)) < 2_400) {
                    continue;
                }
                kept.push((x, y));
            }
            for (x, y) in kept {
                let root = self.local_name(rng, used, x, y);
                let name = match (kind, rng.below(2)) {
                    (FeatureKind::Cape, 0) => format!("{root} Head"),
                    (FeatureKind::Cape, _) => format!("{root} Point"),
                    (_, 0) => format!("{root} Bay"),
                    _ => format!("{root} Cove"),
                };
                out.push(Feature { name, kind, x: x as i32, y: y as i32, size_m: 500, value: 0, note: String::new() });
            }
        }
        // Islets: land cut off from the main island.
        let rn = self.rn();
        let mut landmask = vec![u8::MAX; rn * rn];
        for j in 0..rn {
            for i in 0..rn {
                if self.height_cm[self.cell_of(i as i64 * REGION_CELL_M, j as i64 * REGION_CELL_M)] > 0 {
                    landmask[j * rn + i] = 0;
                }
            }
        }
        let mut isles = components(&landmask, rn, 3);
        isles.sort_by_key(|c| std::cmp::Reverse(c.1.len()));
        for (_, cells) in isles.iter().skip(1).take(6) {
            let (x, y) = centroid(cells, rn);
            let root = self.local_name(rng, used, x, y);
            let name = if cells.len() > 40 { format!("{root} Isle") } else { format!("{root} Holm") };
            out.push(Feature { name, kind: FeatureKind::Islet, x: x as i32, y: y as i32, size_m: isqrt(cells.len() as i64) as i32 * 64, value: 0, note: format!("{} ha", cells.len() as i64 * 128 * 128 / 10_000) });
        }
        // Great woods and mosses.
        for (want, kind, min) in [(Ground::Forest, FeatureKind::Forest, 120usize), (Ground::Marsh, FeatureKind::Moss, 25)] {
            let mut m = vec![u8::MAX; rn * rn];
            for j in 0..rn {
                for i in 0..rn {
                    let g = self.ground[self.cell_of(i as i64 * REGION_CELL_M, j as i64 * REGION_CELL_M)];
                    if g == want || (kind == FeatureKind::Moss && g == Ground::Swamp) {
                        m[j * rn + i] = 0;
                    }
                }
            }
            let mut comps = components(&m, rn, min);
            comps.sort_by_key(|c| std::cmp::Reverse(c.1.len()));
            for (_, cells) in comps.iter().take(5) {
                let (x, y) = centroid(cells, rn);
                let root = self.local_name(rng, used, x, y);
                let biome = self.biome_at_m(x, y);
                let name = match (kind, biome) {
                    (FeatureKind::Moss, _) => {
                        if rng.below(2) == 0 {
                            format!("{root} Moss")
                        } else {
                            format!("{root} Fen")
                        }
                    }
                    (_, Biome::Taiga) => format!("the {root} Pinewoods"),
                    (_, Biome::Rainforest) => format!("{root} Wood"),
                    _ => {
                        if cells.len() > 400 {
                            format!("the Forest of {root}")
                        } else {
                            format!("{root} Wood")
                        }
                    }
                };
                out.push(Feature { name, kind, x: x as i32, y: y as i32, size_m: isqrt(cells.len() as i64) as i32 * 64, value: 0, note: format!("{} ha", cells.len() as i64 * 128 * 128 / 10_000) });
            }
        }
        // Waterfalls: where a river drops several metres in a short run.
        let mut falls: Vec<(i64, i32, i32)> = Vec::new();
        for r in &self.rivers {
            for w in r.pts.windows(6) {
                let drop = (w[0].level_cm - w[5].level_cm) as i64;
                let run = isqrt(((w[5].x - w[0].x) as i64).pow(2) + ((w[5].y - w[0].y) as i64).pow(2)).max(1);
                if drop > 500 && drop * 10 / run > 60 {
                    falls.push((drop, w[2].x, w[2].y));
                }
            }
        }
        falls.sort_by_key(|f| std::cmp::Reverse(f.0));
        let mut kept: Vec<(i64, i64)> = Vec::new();
        for (drop, x, y) in falls {
            if kept.len() >= 5 || kept.iter().any(|&k| dist_m(k, (x as i64, y as i64)) < 1_500) {
                continue;
            }
            kept.push((x as i64, y as i64));
            let root = self.local_name(rng, used, x as i64, y as i64);
            let name = if self.temp_c10[self.cell_of(x as i64, y as i64)] < 70 { format!("{root} Force") } else { format!("the Falls of {root}") };
            out.push(Feature { name, kind: FeatureKind::Waterfall, x, y, size_m: 40, value: drop as i32, note: format!("falls {} m", drop / 100) });
        }
        // Caves in the limestone hillsides.
        let mut caves = 0;
        for j in (step..n - step).step_by(step * 3) {
            for i in (step..n - step).step_by(step * 3) {
                let k = self.idx(i, j);
                if caves >= 3 || self.rock_at_k(k) != Rock::Limestone || self.height_cm[k] < 6_000 {
                    continue;
                }
                let slope = self.slope_permille(i, j);
                if !(180..500).contains(&slope) || (rl_core::lattice(self.params.seed ^ 0xCA5E, i as i64, j as i64) & 7) != 0 {
                    continue;
                }
                let (x, y) = self.sample_m(i, j);
                let root = self.local_name(rng, used, x, y);
                let name = if rng.below(2) == 0 { format!("{root} Hole") } else { format!("the {root} Caves") };
                out.push(Feature { name, kind: FeatureKind::Cave, x: x as i32, y: y as i32, size_m: 30, value: 0, note: "a cave in the limestone".into() });
                caves += 1;
            }
        }
        // Standing stones of the first people, on open heights.
        let first = self.history.peoples.first().map(|p| p.folk.clone()).unwrap_or_default();
        let mut stones = 0;
        let mut spots: Vec<(i64, usize, usize)> = Vec::new();
        for j in (step..n - step).step_by(step * 2) {
            for i in (step..n - step).step_by(step * 2) {
                let k = self.idx(i, j);
                let h = self.height_cm[k] as i64;
                if matches!(self.ground[k], Ground::Heath | Ground::Grass | Ground::Pasture) && (8_000..30_000).contains(&h) && self.slope_permille(i, j) < 120 {
                    spots.push((h + (rl_core::lattice(self.params.seed ^ 0x570E, i as i64, j as i64) & 4095), i, j));
                }
            }
        }
        spots.sort_by_key(|s| std::cmp::Reverse(s.0));
        let mut kept: Vec<(i64, i64)> = Vec::new();
        for (_, i, j) in spots {
            if stones >= (self.params.size_m / 4_000).clamp(1, 6) {
                break;
            }
            let (x, y) = self.sample_m(i, j);
            if kept.iter().any(|&k| dist_m(k, (x, y)) < 2_500) || self.building_near((x * 10, y * 10), 300).is_some() {
                continue;
            }
            kept.push((x, y));
            let root = self.local_name(rng, used, x, y);
            let name = match rng.below(3) {
                0 => format!("the {root} Stones"),
                1 => format!("the {root} Ring"),
                _ => format!("the Dancers of {root}"),
            };
            let note = format!("raised before the {first} came, or so they say");
            out.push(Feature { name, kind: FeatureKind::Stones, x: x as i32, y: y as i32, size_m: 12, value: 0, note });
            stones += 1;
        }
        // Holy wells by the abbeys; old stone bridges; battlefields.
        for s in self.history.sites.iter().filter(|s| s.kind == SiteKind::Abbey) {
            let saint = s.name.split('\'').next().unwrap_or("").to_string();
            let (x, y) = (s.x as i64 + 60, s.y as i64 - 40);
            out.push(Feature { name: format!("{saint}'s Well"), kind: FeatureKind::Well, x: x as i32, y: y as i32, size_m: 4, value: s.founded, note: format!("a holy well by {}", s.name) });
        }
        let mut bridges: Vec<&crate::Bridge> = self.bridges.iter().filter(|b| b.stone).collect();
        bridges.sort_by_key(|b| std::cmp::Reverse(b.len_m));
        let bridge_list: Vec<crate::Bridge> = bridges.into_iter().take(4).copied().collect();
        for b in bridge_list {
            let root = self.local_name(rng, used, b.x as i64, b.y as i64);
            let built = self.history.start + rng.below((crate::history::PRESENT_YEAR - self.history.start).max(1) as u64) as i32;
            out.push(Feature { name: format!("{root} Bridge"), kind: FeatureKind::OldBridge, x: b.x, y: b.y, size_m: b.len_m / 2, value: built, note: format!("{} arches of stone, built {built}", (b.len_m / 12).max(1)) });
        }
        let mut fields = 0;
        for e in &self.history.events {
            if fields >= 6 || !matches!(e.kind, EventKind::Conquest | EventKind::Sacked | EventKind::Siege) {
                continue;
            }
            let Some(si) = e.site else { continue };
            let s = &self.history.sites[si as usize];
            // The field lies outside the place, towards the attacker.
            let (x, y) = (s.x as i64 + 500, s.y as i64 + 300);
            if self.height_cm[self.cell_of(x, y)] <= 0 || out.iter().any(|f| f.kind == FeatureKind::Battlefield && dist_m((f.x as i64, f.y as i64), (x, y)) < 1_000) {
                continue;
            }
            let place = s.name.trim_end_matches(" Castle").to_string();
            out.push(Feature { name: format!("the Field of {place}"), kind: FeatureKind::Battlefield, x: x as i32, y: y as i32, size_m: 400, value: e.year, note: format!("{}: {}", e.year, e.text) });
            fields += 1;
        }
        self.features = out;
    }

    /// The region of a kind that holds a point.
    pub fn region_at(&self, x: i64, y: i64, kind: RegionKind) -> Option<&Region> {
        let rn = self.rn();
        let (i, j) = ((x / REGION_CELL_M).clamp(0, rn as i64 - 1) as usize, (y / REGION_CELL_M).clamp(0, rn as i64 - 1) as usize);
        let k = j * rn + i;
        let id = match kind {
            RegionKind::Political => self.province_id.get(k).map(|&v| v as u16)?,
            RegionKind::Physical => *self.landform_id.get(k)?,
            RegionKind::Climate => *self.climate_id.get(k)?,
        };
        if id == 0 {
            return None;
        }
        // Political ids count from the first region; the others are absolute.
        match kind {
            RegionKind::Political => self.regions.iter().filter(|r| r.kind == RegionKind::Political).nth(id as usize - 1),
            _ => self.regions.get(id as usize - 1),
        }
    }

    /// Where a point is, in words: "2 km south-west of Lykopolis, in the
    /// Vale of Myrida, the County of Lykopolis".
    pub fn describe_place(&self, x: i64, y: i64) -> String {
        let mut out = String::new();
        if let Some(s) = self.settlements.iter().min_by_key(|s| dist_m((s.pos.x.to_num(), s.pos.y.to_num()), (x, y))) {
            let (sx, sy): (i64, i64) = (s.pos.x.to_num(), s.pos.y.to_num());
            let d = dist_m((sx, sy), (x, y));
            if d < s.core_m + 150 {
                out = format!("in {}", s.name);
            } else {
                let dirs = ["east", "north-east", "north", "north-west", "west", "south-west", "south", "south-east"];
                let a = ((y - sy) as f64).atan2((x - sx) as f64);
                let o = ((a / std::f64::consts::FRAC_PI_4).round() as i64).rem_euclid(8) as usize;
                out = format!("{:.1} km {} of {}", d as f64 / 1_000.0, dirs[o], s.name);
            }
        }
        if let Some(r) = self.region_at(x, y, RegionKind::Physical) {
            out += &format!(", in {}", r.name);
        }
        if let Some(r) = self.region_at(x, y, RegionKind::Political) {
            out += &format!(", {}", r.name);
        }
        out
    }
}

/// Connected areas (4-neighbour) of equal class (not `u8::MAX`) at least
/// `min` cells big: (class, cells).
fn components(class: &[u8], rn: usize, min: usize) -> Vec<(u8, Vec<usize>)> {
    let mut seen = vec![false; class.len()];
    let mut out = Vec::new();
    for k0 in 0..class.len() {
        if seen[k0] || class[k0] == u8::MAX {
            continue;
        }
        let c = class[k0];
        let mut comp = vec![k0];
        seen[k0] = true;
        let mut q = 0;
        while q < comp.len() {
            let k = comp[q];
            q += 1;
            let (i, j) = (k % rn, k / rn);
            let mut push = |kk: usize| {
                if !seen[kk] && class[kk] == c {
                    seen[kk] = true;
                    comp.push(kk);
                }
            };
            if i > 0 {
                push(k - 1);
            }
            if i + 1 < rn {
                push(k + 1);
            }
            if j > 0 {
                push(k - rn);
            }
            if j + 1 < rn {
                push(k + rn);
            }
        }
        if comp.len() >= min {
            out.push((c, comp));
        }
    }
    out
}

/// The member cell nearest the mean, in metres (so a crescent's label sits on it).
fn centroid(cells: &[usize], rn: usize) -> (i64, i64) {
    let (mut sx, mut sy) = (0i64, 0i64);
    for &c in cells {
        sx += (c % rn) as i64;
        sy += (c / rn) as i64;
    }
    let (mx, my) = (sx / cells.len().max(1) as i64, sy / cells.len().max(1) as i64);
    let best = cells.iter().min_by_key(|&&c| ((c % rn) as i64 - mx).pow(2) + ((c / rn) as i64 - my).pow(2)).copied().unwrap_or(0);
    ((best % rn) as i64 * REGION_CELL_M, (best / rn) as i64 * REGION_CELL_M)
}
