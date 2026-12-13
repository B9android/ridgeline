//! Territory: who holds each town, why a town is or is not falling, and
//! who holds each province of the island.
//!
//! A town changes hands by siege (see `Sim::ownership_step`). This module
//! reads the same evidence the siege does, the men near the town, and
//! names the state in words the player can act on: "besieged, 2 of 4
//! hours", "too few to take it: 280 men against a garrison of 400",
//! "contested: their foot is within 800 m".
//!
//! Provinces are the political regions of the island (`rl_world::regions`),
//! each the country round a chartered town, its seat. A side holds a
//! province when it holds the seat and at least half of the province's
//! towns; a held province adds to its holder's coin and doctrine.

use crate::campaign::{Campaign, HOLD_M, Town};
use crate::{Arm, Morale, Side, Sim};
use rl_core::{V2, fxi};
use rl_world::RegionKind;

/// Men near a town, per side: (formed foot and guns, horse).
pub type Near = [(u32, u32); 2];

/// What is happening at a town this hour, as the siege rules see it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TownState {
    /// Nobody about: the garrison mends.
    Quiet,
    /// The holder's own men are in the town.
    Holding,
    /// Both sides have troops near: the fight decides it, the siege waits.
    Contested,
    /// Formed foot stronger than the garrison invest it: hours held of the
    /// hours it takes.
    Siege { by: Side, hours: u32, of: u32 },
    /// Foot near the town, but no more than the garrison: it holds out.
    TooFew { by: Side, men: u32, garrison: u32 },
    /// Horse alone cannot take a town, only raid it.
    HorseOnly { by: Side },
}

impl TownState {
    /// The state in a line for a tooltip.
    pub fn describe(self, side_name: impl Fn(Side) -> &'static str) -> String {
        match self {
            TownState::Quiet => "Quiet".into(),
            TownState::Holding => "Its holder's troops are in the town".into(),
            TownState::Contested => "Contested: both sides have troops within 800 m".into(),
            TownState::Siege { by, hours, of } => format!("Besieged by the {}: {hours} of {of} h", side_name(by)),
            TownState::TooFew { by, men, garrison } => {
                format!("The {} have too few to take it: {men} foot and guns against a garrison of {garrison}", side_name(by))
            }
            TownState::HorseOnly { by } => format!("The {} horse can raid it but not take it: bring foot or guns", side_name(by)),
        }
    }
}

/// A province: the country round a seat, and the towns in it.
#[derive(Clone, Debug)]
pub struct Province {
    pub name: String,
    /// The seat, an index into `Campaign::towns`.
    pub seat: u32,
    /// Every town in the province (the seat included).
    pub towns: Vec<u32>,
    /// Every region in it (indices into `Campaign::regions`).
    pub regions: Vec<u32>,
    /// Centroid, metres.
    pub centre: (i32, i32),
    pub owner: Option<Side>,
}

/// Money a held province adds to each of its towns' yield, per cent.
pub const PROVINCE_MONEY_PCT: u32 = 25;
/// Doctrine merit (tenths of a point) a held province adds each day.
pub const PROVINCE_MERIT: u32 = 2;

impl Province {
    /// Who holds the province: the side that holds the seat and at least
    /// half its regions (or, without regions, half its towns). Otherwise
    /// nobody.
    pub fn holder(&self, towns: &[Town], regions: &[Region]) -> Option<Side> {
        let seat = towns.get(self.seat as usize)?.owner?;
        let (held, of) = self.count(towns, regions, seat);
        (held * 2 >= of).then_some(seat)
    }

    /// (held by the side, of all): regions, or towns where there are none.
    fn count(&self, towns: &[Town], regions: &[Region], side: Side) -> (usize, usize) {
        if self.regions.is_empty() {
            (self.towns.iter().filter(|&&t| towns[t as usize].owner == Some(side)).count(), self.towns.len())
        } else {
            (self.regions.iter().filter(|&&r| regions[r as usize].owner == Some(side)).count(), self.regions.len())
        }
    }

    /// What the side still lacks to hold the province: its seat? and how
    /// many more regions (or towns).
    pub fn wanting(&self, towns: &[Town], regions: &[Region], side: Side) -> (bool, usize) {
        let seat = towns[self.seat as usize].owner == Some(side);
        let (held, of) = self.count(towns, regions, side);
        (!seat, of.div_ceil(2).saturating_sub(held))
    }
}

/// The provinces of the island, with the campaign's towns sorted into
/// them. A town's index matches `World::settlements` (as the campaign
/// builds them), so the seat of each political region is a town.
pub fn provinces(world: &rl_world::World, towns: &[Town]) -> Vec<Province> {
    let political: Vec<&rl_world::Region> = world.regions.iter().filter(|r| r.kind == RegionKind::Political).collect();
    let mut out: Vec<Province> = Vec::new();
    for r in &political {
        let Some(seat) = r.seat.map(u32::from) else { continue };
        if towns.get(seat as usize).is_none_or(|t| t.name != world.settlements[seat as usize].name) {
            continue;
        }
        out.push(Province { name: r.name.clone(), seat, towns: Vec::new(), regions: Vec::new(), centre: (r.cx, r.cy), owner: None });
    }
    for (i, t) in towns.iter().enumerate() {
        let (x, y) = (t.pos.x.to_num::<i64>(), t.pos.y.to_num::<i64>());
        let Some(r) = world.region_at(x, y, RegionKind::Political) else { continue };
        // The seat's own province wins, whatever the grid says at its door.
        let k = out.iter().position(|p| p.seat as usize == i).or_else(|| out.iter().position(|p| r.seat.map(u32::from) == Some(p.seat)));
        if let Some(k) = k {
            out[k].towns.push(i as u32);
        }
    }
    for p in &mut out {
        if !p.towns.contains(&p.seat) {
            p.towns.insert(0, p.seat);
        }
        p.owner = p.holder(towns, &[]);
    }
    out
}

/// Divide a campaign's island: its provinces, and the regions within them.
pub fn divide(world: &rl_world::World, c: &mut Campaign) {
    c.provinces = provinces(world, &c.towns);
    let (grid, mut regions) = self::regions(world, &c.towns);
    for (k, r) in regions.iter_mut().enumerate() {
        let (x, y) = (r.centre.x.to_num::<i64>(), r.centre.y.to_num::<i64>());
        let by_town = r.town.and_then(|t| c.provinces.iter().position(|p| p.towns.contains(&t)));
        let by_ground = world.region_at(x, y, RegionKind::Political).and_then(|w| c.provinces.iter().position(|p| w.seat.map(u32::from) == Some(p.seat)));
        if let Some(p) = by_town.or(by_ground) {
            r.province = Some(p as u32);
            c.provinces[p].regions.push(k as u32);
        }
    }
    c.regions = regions;
    c.region_map = std::sync::Arc::new(grid);
    for p in &mut c.provinces {
        p.owner = p.holder(&c.towns, &c.regions);
    }
}

impl Campaign {
    /// The province a town lies in.
    pub fn province_of(&self, town: u32) -> Option<usize> {
        self.provinces.iter().position(|p| p.towns.contains(&town))
    }

    /// Provinces a side holds.
    pub fn provinces_held(&self, side: Side) -> usize {
        self.provinces.iter().filter(|p| p.owner == Some(side)).count()
    }

    /// Re-read who holds each province; log the ones that change hands.
    pub(crate) fn provinces_step(&mut self, tick: u64) {
        for (k, p) in self.provinces.iter_mut().enumerate() {
            let now = p.holder(&self.towns, &self.regions);
            if now != p.owner {
                p.owner = now;
                self.province_events.push((tick, k as u32, now));
            }
        }
    }
}

impl Sim {
    /// Men near a town, per side: (formed foot and guns, horse). Routing
    /// men do not count.
    pub fn near_town(&self, t: &Town) -> Near {
        let mut near = [(0u32, 0u32); 2];
        for b in &self.bns {
            if b.alive > 0 && b.morale != Morale::Routing && b.pos.dist(t.pos) < fxi(HOLD_M) {
                let n = &mut near[b.side.idx()];
                if b.kind == Arm::Cavalry {
                    n.1 += b.alive;
                } else {
                    n.0 += b.alive;
                }
            }
        }
        near
    }

    /// What is happening at a campaign town now (see [`TownState`]).
    pub fn town_state(&self, town: u32) -> Option<TownState> {
        let t = self.campaign.as_ref()?.towns.get(town as usize)?;
        Some(town_state(t, self.near_town(t)))
    }
}

/// Which side, if any, contests a town alone. A side is present with any
/// formed men near; but a few enemy horse do not stop a siege by foot: the
/// foe's horse contest it only when they are as many as the besieging foot.
pub(crate) fn alone(near: &Near) -> Option<Side> {
    let present = |s: Side| near[s.idx()].0 + near[s.idx()].1 > 0;
    let contests = |s: Side| {
        let (foot, horse) = near[s.idx()];
        let (their_foot, _) = near[s.foe().idx()];
        foot > 0 || horse > 0 && horse >= their_foot
    };
    match (present(Side::French), present(Side::Allied)) {
        (true, false) => Some(Side::French),
        (false, true) => Some(Side::Allied),
        (false, false) => None,
        // Both near: one side's foot against the other's scouts.
        (true, true) => match (contests(Side::French), contests(Side::Allied)) {
            (true, false) => Some(Side::French),
            (false, true) => Some(Side::Allied),
            _ => None,
        },
    }
}

/// The state of a town given the men near it.
pub fn town_state(t: &Town, near: Near) -> TownState {
    let present = |s: Side| near[s.idx()].0 + near[s.idx()].1 > 0;
    let alone = alone(&near);
    if let Some(o) = t.owner
        && (alone == Some(o) || alone.is_none() && !present(o.foe()))
    {
        return if present(o) { TownState::Holding } else { TownState::Quiet };
    }
    let Some(s) = alone else {
        return if present(Side::French) || present(Side::Allied) { TownState::Contested } else { TownState::Quiet };
    };
    if t.owner == Some(s) {
        return TownState::Holding;
    }
    let (foot, horse) = near[s.idx()];
    if foot > t.garrison {
        let hours = match t.siege {
            Some((w, h)) if w == s => h,
            _ => 0,
        };
        TownState::Siege { by: s, hours, of: t.capture_hours() }
    } else if foot > 0 {
        TownState::TooFew { by: s, men: foot, garrison: t.garrison }
    } else if horse > 0 {
        TownState::HorseOnly { by: s }
    } else {
        TownState::Quiet
    }
}

// ---------------------------------------------------------------------------
// Regions: the whole island, divided.
//
// Every place of the island lies in a region: the cells of a Voronoi
// diagram whose seeds are the towns (each town's country round it) and,
// between them, seeds about two kilometres apart over open land. A region
// with a town in it follows the town: take the town to take its country.
// Open country is taken by holding it: formed troops of one side alone in
// the region (a few enemy scouts aside) for the region's hold time.

/// Side of a region-grid cell, metres.
pub const REGION_GRID_M: i64 = 128;
/// About how far apart the seeds of open-country regions lie, metres.
pub const REGION_SPACING_M: i64 = 1_600;
/// How far a town's own country reaches, metres: beyond it the open
/// country begins.
pub const TOWN_COUNTRY_M: i64 = 900;
/// Fewest formed men that hold a region (a picket of horse will do).
pub const REGION_MIN_MEN: u32 = 50;
/// Coin a held open-country region yields its holder each hour.
pub const REGION_MONEY: u32 = 1;

/// Which region each cell of the island lies in.
#[derive(Clone, Debug, Default)]
pub struct RegionGrid {
    /// Cells along a side.
    pub n: usize,
    /// Region index + 1 per cell; 0 for the sea and the lakes.
    pub id: Vec<u16>,
}

impl RegionGrid {
    /// The region at a point (an index into `Campaign::regions`).
    pub fn at_m(&self, x: f32, y: f32) -> Option<u32> {
        if self.n == 0 || x < 0.0 || y < 0.0 {
            return None;
        }
        let (i, j) = ((x as i64 / REGION_GRID_M) as usize, (y as i64 / REGION_GRID_M) as usize);
        if i >= self.n || j >= self.n {
            return None;
        }
        match self.id[j * self.n + i] {
            0 => None,
            k => Some(k as u32 - 1),
        }
    }
    pub fn at(&self, p: V2) -> Option<u32> {
        let (x, y) = p.to_f32();
        self.at_m(x, y)
    }
}

/// A region of the island.
#[derive(Clone, Debug)]
pub struct Region {
    pub name: String,
    /// Its seed: the town, or a point of open country.
    pub centre: V2,
    /// The town it is the country of (an index into `Campaign::towns`).
    pub town: Option<u32>,
    /// The province it lies in (an index into `Campaign::provinces`).
    pub province: Option<u32>,
    /// Land cells (each `REGION_GRID_M` square).
    pub cells: u32,
    pub owner: Option<Side>,
    /// Being taken: by whom, and minutes held so far.
    pub hold: Option<(Side, u32)>,
}

impl Region {
    pub fn km2(&self) -> f32 {
        self.cells as f32 * (REGION_GRID_M * REGION_GRID_M) as f32 / 1e6
    }
    /// Minutes one side must hold the region alone to take it: half an
    /// hour, more for a wide country (an hour at most).
    pub fn take_minutes(&self) -> u32 {
        (20 + (self.km2() * 3.0) as u32).min(60)
    }
}

/// What is happening in an open-country region now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegionState {
    /// It follows its town: take the town to take it.
    FollowsTown(u32),
    Quiet,
    Holding,
    Contested,
    Taking { by: Side, minutes: u32, of: u32 },
    TooFew { by: Side, men: u32 },
}

impl RegionState {
    pub fn describe(self, side_name: impl Fn(Side) -> &'static str, town_name: impl Fn(u32) -> String) -> String {
        match self {
            RegionState::FollowsTown(t) => format!("The country of {}: whoever holds the town holds it", town_name(t)),
            RegionState::Quiet => "Quiet".into(),
            RegionState::Holding => "Its holder's troops are in it".into(),
            RegionState::Contested => "Contested: both sides have troops in it".into(),
            RegionState::Taking { by, minutes, of } => format!("Being taken by the {}: {minutes} of {of} min", side_name(by)),
            RegionState::TooFew { by, men } => {
                format!("The {} have too few in it to hold it: {men} men of the {REGION_MIN_MEN} it takes", side_name(by))
            }
        }
    }
}

/// Divide the island into regions round the towns and seeds of open
/// country. Deterministic from the world.
pub fn regions(world: &rl_world::World, towns: &[Town]) -> (RegionGrid, Vec<Region>) {
    let size = world.size_m();
    let n = (size / REGION_GRID_M) as usize + 1;
    let land = |x: i64, y: i64| !world.ground_at_m(x.clamp(0, size - 1), y.clamp(0, size - 1)).is_water();
    // Seeds: (x, y, town, weight per mille). A town's country reaches a
    // little further than open country's.
    let mut seeds: Vec<(i64, i64, Option<u32>, i64)> = towns
        .iter()
        .enumerate()
        .map(|(i, t)| (t.pos.x.to_num::<i64>(), t.pos.y.to_num::<i64>(), Some(i as u32), 1_000))
        .collect();
    let s = REGION_SPACING_M;
    let mut h = world.params.seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x7e44;
    let mut next = || {
        // splitmix64: the jitter of the open-country seeds.
        h = h.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = h;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    };
    let mut gy = s / 2;
    while gy < size {
        let mut gx = s / 2;
        while gx < size {
            let jx = (next() % (s as u64 * 6 / 10)) as i64 - s * 3 / 10;
            let jy = (next() % (s as u64 * 6 / 10)) as i64 - s * 3 / 10;
            let (x, y) = (gx + jx, gy + jy);
            let far = seeds.iter().all(|&(sx, sy, town, _)| {
                let gap = if town.is_some() { TOWN_COUNTRY_M } else { s * 6 / 10 };
                (sx - x).pow(2) + (sy - y).pow(2) > gap.pow(2)
            });
            if x > 0 && y > 0 && x < size && y < size && land(x, y) && far {
                seeds.push((x, y, None, 1_000));
            }
            gx += s;
        }
        gy += s;
    }
    // Buckets of seeds, a spacing square, for the nearest-seed search.
    let bn = (size / s) as usize + 1;
    let mut buckets: Vec<Vec<usize>> = vec![Vec::new(); bn * bn];
    for (k, &(x, y, _, _)) in seeds.iter().enumerate() {
        buckets[(y / s).clamp(0, bn as i64 - 1) as usize * bn + (x / s).clamp(0, bn as i64 - 1) as usize].push(k);
    }
    let nearest = |x: i64, y: i64| -> Option<usize> {
        let (bi, bj) = ((x / s) as i64, (y / s) as i64);
        let score = |k: usize| {
            let (sx, sy, town, w) = seeds[k];
            let d = isqrt((sx - x).pow(2) + (sy - y).pow(2));
            // A town's country ends a little way out; past that it yields
            // to open country (it still takes what nothing else reaches).
            let d = if town.is_some() && d > TOWN_COUNTRY_M { TOWN_COUNTRY_M + (d - TOWN_COUNTRY_M) * 4 } else { d };
            d * w
        };
        let mut best: Option<(i64, usize)> = None;
        for r in [2i64, 4] {
            for j in (bj - r).max(0)..=(bj + r).min(bn as i64 - 1) {
                for i in (bi - r).max(0)..=(bi + r).min(bn as i64 - 1) {
                    for &k in &buckets[j as usize * bn + i as usize] {
                        let d = score(k);
                        if best.is_none_or(|b| (d, k) < b) {
                            best = Some((d, k));
                        }
                    }
                }
            }
            if best.is_some() {
                break;
            }
        }
        best.map(|b| b.1).or_else(|| (0..seeds.len()).min_by_key(|&k| (score(k), k)))
    };
    let mut raw = vec![u32::MAX; n * n];
    let mut cells = vec![0u32; seeds.len()];
    for j in 0..n {
        for i in 0..n {
            let (x, y) = (i as i64 * REGION_GRID_M + REGION_GRID_M / 2, j as i64 * REGION_GRID_M + REGION_GRID_M / 2);
            if x >= size || y >= size || !land(x, y) {
                continue;
            }
            if let Some(k) = nearest(x, y) {
                raw[j * n + i] = k as u32;
                cells[k] += 1;
            }
        }
    }
    // Keep the seeds that hold ground (towns always, so indices of towns
    // stay meaningful); renumber.
    let mut index = vec![u32::MAX; seeds.len()];
    let mut out: Vec<Region> = Vec::new();
    for (k, &(x, y, town, _)) in seeds.iter().enumerate() {
        if cells[k] == 0 && town.is_none() {
            continue;
        }
        index[k] = out.len() as u32;
        out.push(Region {
            name: String::new(),
            centre: V2::from_int(x, y),
            town,
            province: None,
            cells: cells[k],
            owner: town.and_then(|t| towns[t as usize].owner),
            hold: None,
        });
    }
    let id: Vec<u16> = raw.iter().map(|&k| if k == u32::MAX { 0 } else { index[k as usize] as u16 + 1 }).collect();
    // Names: a town's country bears its name; open country is named from
    // the nearest town and the way to it.
    let dirs = ["east", "north-east", "north", "north-west", "west", "south-west", "south", "south-east"];
    let mut used: Vec<String> = Vec::new();
    for r in out.iter_mut() {
        r.name = if let Some(t) = r.town {
            towns[t as usize].name.clone()
        } else if let Some(t) = towns.iter().min_by_key(|t| t.pos.dist(r.centre)) {
            let d = r.centre - t.pos;
            let a = (d.y.to_num::<f64>()).atan2(d.x.to_num::<f64>());
            let o = ((a / std::f64::consts::FRAC_PI_4).round() as i64).rem_euclid(8) as usize;
            // The landscape's own name where it is free (the Thalene
            // Fells, the Vale of Myrida), else the fields by the town.
            let land_name = world
                .region_at(r.centre.x.to_num(), r.centre.y.to_num(), RegionKind::Physical)
                .map(|w| w.name.clone())
                .filter(|n| !used.contains(n));
            if let Some(n) = land_name {
                used.push(n.clone());
                r.name = n;
                continue;
            }
            let base = format!("the fields {} of {}", dirs[o], t.name);
            if used.contains(&base) { format!("the far fields {} of {}", dirs[o], t.name) } else { base }
        } else {
            "the open country".into()
        };
        if used.contains(&r.name) {
            r.name = format!("{} ({})", r.name, used.iter().filter(|u| u.starts_with(&r.name)).count() + 1);
        }
        used.push(r.name.clone());
    }
    // Open country takes its first holder from the nearest town near it.
    for k in 0..out.len() {
        if out[k].town.is_some() {
            continue;
        }
        let c = out[k].centre;
        if let Some(t) = towns.iter().filter(|t| t.pos.dist(c) < fxi(REGION_SPACING_M * 12 / 10)).min_by_key(|t| t.pos.dist(c)) {
            out[k].owner = t.owner;
        }
    }
    (RegionGrid { n, id }, out)
}

fn isqrt(v: i64) -> i64 {
    (v.max(0) as f64).sqrt() as i64
}

impl Campaign {
    /// Regions a side holds.
    pub fn regions_held(&self, side: Side) -> usize {
        self.regions.iter().filter(|r| r.owner == Some(side)).count()
    }
}

impl Sim {
    /// Formed men of each side in each region, and the state of one region.
    fn men_in_regions(&self) -> Vec<Near> {
        let Some(c) = self.campaign.as_ref() else { return Vec::new() };
        let mut men = vec![[(0u32, 0u32); 2]; c.regions.len()];
        for b in &self.bns {
            if b.alive == 0 || b.morale == Morale::Routing {
                continue;
            }
            if let Some(k) = c.region_map.at(b.pos) {
                let m = &mut men[k as usize][b.side.idx()];
                if b.kind == Arm::Cavalry {
                    m.1 += b.alive;
                } else {
                    m.0 += b.alive;
                }
            }
        }
        men
    }

    /// What is happening in a region now.
    pub fn region_state(&self, k: u32) -> Option<RegionState> {
        let c = self.campaign.as_ref()?;
        let r = c.regions.get(k as usize)?;
        if let Some(t) = r.town {
            return Some(RegionState::FollowsTown(t));
        }
        let near = self.men_in_regions()[k as usize];
        Some(region_state(r, near))
    }

    /// The region minute: open country changes hands; towns' countries
    /// follow their towns; provinces follow their regions.
    pub(crate) fn regions_step(&mut self) {
        let men = self.men_in_regions();
        let tick = self.tick;
        let Some(c) = self.campaign.as_mut() else { return };
        for (k, r) in c.regions.iter_mut().enumerate() {
            let before = r.owner;
            if let Some(t) = r.town {
                let t = &c.towns[t as usize];
                r.owner = t.owner;
                r.hold = t.siege.map(|(s, h)| (s, h * 60));
            } else {
                match region_state(r, men[k]) {
                    RegionState::Taking { by, minutes, of } => {
                        if minutes + 1 >= of {
                            r.owner = Some(by);
                            r.hold = None;
                        } else {
                            r.hold = Some((by, minutes + 1));
                        }
                    }
                    RegionState::Holding | RegionState::Quiet => r.hold = None,
                    // A fight in it, or too few: the count waits.
                    _ => {}
                }
            }
            if r.owner != before {
                c.region_events.push((tick, k as u32, r.owner));
            }
        }
        c.provinces_step(tick);
    }
}

/// The state of an open-country region given the men in it.
pub fn region_state(r: &Region, near: Near) -> RegionState {
    let total = |s: Side| near[s.idx()].0 + near[s.idx()].1;
    let present = |s: Side| total(s) > 0;
    let alone = alone(&near);
    if let Some(o) = r.owner
        && (alone == Some(o) || alone.is_none() && !present(o.foe()))
    {
        return if present(o) { RegionState::Holding } else { RegionState::Quiet };
    }
    let Some(s) = alone else {
        return if present(Side::French) || present(Side::Allied) { RegionState::Contested } else { RegionState::Quiet };
    };
    if r.owner == Some(s) {
        return RegionState::Holding;
    }
    if total(s) < REGION_MIN_MEN {
        return RegionState::TooFew { by: s, men: total(s) };
    }
    let minutes = match r.hold {
        Some((w, m)) if w == s => m,
        _ => 0,
    };
    RegionState::Taking { by: s, minutes, of: r.take_minutes() }
}
