//! World generation and the shared ground queries.
//!
//! One continuous island, generated from a seed with integer maths only, so the
//! sim (fixed point) and the renderer (f32) read exactly the same ground.
//!
//! Pipeline (each step is its own module):
//!
//! 1. `shape`: island outline, rolling hills, ridge spines and a mountain
//!    massif (warped fBm and ridged noise × a radial falloff).
//! 2. `hydro`: depression-filled D8 routing, glacial basins that fill into
//!    lakes, river polylines that meander in the lowlands, grow wider
//!    downstream and are carved into the ground; soil wetness.
//! 3. `land`: land cover from height, slope and wetness: beach, grass,
//!    heath, forest, swamp, marsh, rock, alpine.
//! 4. `geology` and `climate`: rock provinces, ores and stone; a prevailing
//!    wind whose rain falls on the windward hills (and feeds the rivers),
//!    temperature by height, and the biomes they make.
//! 5. `history`: peoples land, found settlements, trade, lay roads, fight,
//!    raise castles and abbeys and open mines over centuries; what survives
//!    is the island's towns (`settle` lays out their cores and farmland),
//!    its road network (`roads`: highways and roads by A*, with bridges),
//!    and its ruins, all recorded in a chronicle (`World::history`).
//! 5b. `harbours`: quays for the ports and sea lanes between them.
//! 6. `forts`: the city's citadel and wall, redoubts covering river bridges.
//! 7. `buildings`: houses along streets and roads, churches, town halls,
//!    mills, inns, farmsteads with their tracks and fords, barracks; a 64 m
//!    grid indexes them.
//! 8. `fauna`: herds on pastures and game in the woods.
//!
//! Heights are stored in centimetres on a coarse grid (`spacing_m`), and
//! battle-scale detail is synthesised on demand from hashed noise, so it is
//! identical every time and has no tile edges. `query` holds everything the
//! sim asks of the ground: height, going (with mud, snow and floods), cover,
//! line of sight through woods and buildings, and forage.

use rl_core::V2;

mod buildings;
mod climate;
mod fauna;
mod forts;
mod settings;
mod geology;
mod harbours;
mod heritage;
pub mod history;
mod hydro;
mod land;
mod names;
mod noise;
pub mod regions;
mod query;
mod roads;
mod settle;
mod shape;
pub mod training;
pub mod ways;

pub use climate::{Biome, Climate};
pub use settings::{GenSettings, PRESETS, SLIDERS, Slider};
pub use geology::{Deposit, Mineral, Rock};
pub use harbours::{Harbour, HarbourKind};
pub use history::History;
pub use query::Conditions;
pub use regions::{Feature, FeatureKind, Region, RegionKind};
pub use ways::{Surface, Way, WayKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Ground {
    Sea,
    Beach,
    Grass,
    Field,
    Forest,
    Marsh,
    Rock,
    River,
    Road,
    Town,
    // Added by the terrain overhaul (appended so existing values keep their numbers).
    Lake,
    /// Wooded wetland: slow, gives some cover and blocks sight.
    Swamp,
    /// Grazing with hedges and stock: firm going, good forage.
    Pasture,
    Orchard,
    /// Dry moorland on hills: open, poor forage.
    Heath,
    /// Thin high meadow and scree above the tree line.
    Alpine,
    Bridge,
    /// A shallow crossing of a river: wadeable unless the river is in flood.
    Ford,
    /// Rampart or parapet of a permanent fortification.
    Fort,
}

impl Ground {
    pub const ALL: [Ground; 19] = [
        Ground::Sea,
        Ground::Beach,
        Ground::Grass,
        Ground::Field,
        Ground::Forest,
        Ground::Marsh,
        Ground::Rock,
        Ground::River,
        Ground::Road,
        Ground::Town,
        Ground::Lake,
        Ground::Swamp,
        Ground::Pasture,
        Ground::Orchard,
        Ground::Heath,
        Ground::Alpine,
        Ground::Bridge,
        Ground::Ford,
        Ground::Fort,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Ground::Sea => "sea",
            Ground::Beach => "beach",
            Ground::Grass => "grass",
            Ground::Field => "fields",
            Ground::Forest => "forest",
            Ground::Marsh => "marsh",
            Ground::Rock => "rock",
            Ground::River => "river",
            Ground::Road => "road",
            Ground::Town => "town",
            Ground::Lake => "lake",
            Ground::Swamp => "swamp",
            Ground::Pasture => "pasture",
            Ground::Orchard => "orchard",
            Ground::Heath => "heath",
            Ground::Alpine => "alpine",
            Ground::Bridge => "bridge",
            Ground::Ford => "ford",
            Ground::Fort => "fort",
        }
    }
    /// Open or standing water (not bridges or fords).
    pub fn is_water(self) -> bool {
        matches!(self, Ground::Sea | Ground::River | Ground::Lake)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct WorldParams {
    pub seed: u64,
    /// Island side length in metres.
    pub size_m: i64,
    /// Base grid spacing in metres.
    pub spacing_m: i64,
}

impl Default for WorldParams {
    fn default() -> Self {
        // The design target is ~60 km; the default stays at 12 km so that
        // generation and the first render stay fast.
        WorldParams { seed: 1809, size_m: 12_288, spacing_m: 16 }
    }
}

#[derive(Clone, Debug)]
pub struct Settlement {
    pub name: String,
    pub pos: V2,
    /// 0 = town (a city is a town with `city`), 1 = village, 2 = hamlet.
    pub rank: u8,
    /// The island's capital: the largest town, walled, with a citadel.
    pub city: bool,
    /// On the coast.
    pub port: bool,
    /// A river runs through or past it.
    pub river: bool,
    /// Has a wall or a citadel: garrisons hold out longer.
    pub fortified: bool,
    /// Radius of the built-up core in metres.
    pub core_m: i64,
    /// Its record in `World::history.sites`.
    pub site: u32,
    /// Year of its founding.
    pub founded: i32,
    /// The people who hold it (index into `history.peoples`).
    pub people: u8,
    /// Inhabitants at the present.
    pub pop: u32,
    /// Walled in its history (the capital's bastions come from `forts`).
    pub walled: bool,
    /// The deposit it still works (index into `World::deposits`).
    pub mine: Option<u16>,
}

/// One point of a river's centre line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RiverPt {
    pub x: i32,
    pub y: i32,
    /// Channel width in metres.
    pub w: u16,
    /// Water surface in centimetres.
    pub level_cm: i32,
}

#[derive(Clone, Debug)]
pub struct River {
    /// Source to mouth (the sea, a lake or a larger river).
    pub pts: Vec<RiverPt>,
}

#[derive(Clone, Copy, Debug)]
pub struct Lake {
    pub level_cm: i32,
    /// Centroid, metres.
    pub cx: i32,
    pub cy: i32,
    pub cells: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct Bridge {
    /// Centre, metres.
    pub x: i32,
    pub y: i32,
    /// Direction of the road over it, unit × 1024.
    pub dx: i32,
    pub dy: i32,
    pub len_m: i32,
    pub width_m: i32,
    /// Stone arches on highways, timber elsewhere.
    pub stone: bool,
    /// Deck height in centimetres.
    pub deck_cm: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ford {
    pub x: i32,
    pub y: i32,
    /// Along the crossing, unit × 1024.
    pub dx: i32,
    pub dy: i32,
    pub len_m: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum BuildingKind {
    House,
    Townhouse,
    Church,
    Cathedral,
    TownHall,
    Inn,
    Farmhouse,
    Barn,
    Watermill,
    Windmill,
    Barracks,
    Magazine,
    Warehouse,
    // Added by the history overhaul (appended so existing values keep their numbers).
    /// Roofless walls of a house, church or hall left from the past.
    Ruin,
    /// A castle's keep: standing, or ruined (`Ruin` walls round it).
    Keep,
    /// An abbey's cloister range.
    Cloister,
    /// A pit head or quarry shed with its spoil heap.
    MineHead,
    /// A lighthouse on the point by a port.
    Lighthouse,
}

/// A building's footprint: an oriented rectangle. Positions in decimetres so
/// sim and renderer agree to 10 cm without floats.
#[derive(Clone, Copy, Debug)]
pub struct Building {
    pub x_dm: i32,
    pub y_dm: i32,
    /// Long axis, unit × 1024.
    pub ux: i32,
    pub uy: i32,
    /// Half length (along `u`) and half width, decimetres.
    pub half_l_dm: i32,
    pub half_w_dm: i32,
    /// Eaves and ridge above the ground, decimetres.
    pub eave_dm: i32,
    pub ridge_dm: i32,
    pub kind: BuildingKind,
    /// Index of its settlement, or `u16::MAX` for a lone farm or fort.
    pub settlement: u16,
}

impl Building {
    pub fn centre_m(&self) -> (f32, f32) {
        (self.x_dm as f32 / 10.0, self.y_dm as f32 / 10.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum FortKind {
    /// A five-bastioned star fort beside the city.
    Citadel,
    /// An earth redoubt on a height covering a bridge.
    Redoubt,
    /// The city's bastioned wall, with gates where the roads pass.
    TownWall,
}

#[derive(Clone, Copy, Debug)]
pub struct Fort {
    pub x: i32,
    pub y: i32,
    pub r_m: i32,
    pub kind: FortKind,
    pub settlement: Option<u16>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum HerdKind {
    Cattle,
    Sheep,
    Horses,
    Deer,
}

#[derive(Clone, Copy, Debug)]
pub struct Herd {
    pub x: i32,
    pub y: i32,
    pub kind: HerdKind,
    pub count: u8,
}

#[derive(Clone, Copy, Debug)]
pub struct Farm {
    pub x: i32,
    pub y: i32,
    pub settlement: u16,
}

#[derive(Clone, Debug)]
pub struct World {
    pub params: WorldParams,
    /// Samples per side.
    pub n: usize,
    /// Heights in centimetres above sea level (negative = sea).
    pub height_cm: Vec<i32>,
    pub ground: Vec<Ground>,
    /// D8 flow accumulation (cells draining through each sample).
    pub flow: Vec<u32>,
    /// River channel width in metres at each sample (0 = no river).
    pub river_w: Vec<u8>,
    /// Soil wetness 0..255: how fast the ground turns to mud.
    pub wet: Vec<u8>,
    /// Road class at each sample: 0 none, 1 track, 2 road, 3 highway.
    pub road_class: Vec<u8>,
    /// Lake index + 1 at each sample (0 = none).
    pub lake_id: Vec<u16>,
    pub settlements: Vec<Settlement>,
    /// Road polylines in metres (highways and roads; the march graph).
    pub roads: Vec<Vec<V2>>,
    /// Class of each road in `roads`: 2 road, 3 highway.
    pub road_kind: Vec<u8>,
    /// Farm tracks: painted as class-1 road, not part of the march graph.
    pub tracks: Vec<Vec<V2>>,
    /// Town streets (render only; the ground under them is `Town`).
    pub streets: Vec<Vec<V2>>,
    pub rivers: Vec<River>,
    pub lakes: Vec<Lake>,
    pub bridges: Vec<Bridge>,
    pub fords: Vec<Ford>,
    pub forts: Vec<Fort>,
    pub buildings: Vec<Building>,
    pub farms: Vec<Farm>,
    pub herds: Vec<Herd>,
    /// The settings the island was generated with.
    pub settings: GenSettings,
    /// Bedrock at each sample (`Rock as u8`).
    pub rock: Vec<u8>,
    /// Mean annual temperature at each sample, tenths of a degree C.
    pub temp_c10: Vec<i16>,
    /// Mean annual rain at each sample, mm.
    pub rain_mm: Vec<u16>,
    /// Biome at each sample (`Biome as u8`).
    pub biome: Vec<u8>,
    pub climate: Climate,
    /// Ores, coal, salt and stone.
    pub deposits: Vec<Deposit>,
    /// The island's past: peoples, sites (living and ruined), events, roads.
    pub history: History,
    /// Quays and coves where boats tie up.
    pub harbours: Vec<Harbour>,
    /// Sea lanes between harbours (and out to the open sea), metres.
    pub sea_lanes: Vec<Vec<V2>>,
    /// Political, physical and climate regions (see `regions`).
    pub regions: Vec<Region>,
    /// Named features and landmarks: peaks, rivers, bays, stones, battlefields.
    pub features: Vec<Feature>,
    /// Region ids on the `regions::REGION_CELL_M` grid (0 = none).
    pub(crate) province_id: Vec<u8>,
    pub(crate) landform_id: Vec<u16>,
    pub(crate) climate_id: Vec<u16>,
    /// The road hierarchy: every road, track, street, path and trail.
    pub ways: Vec<Way>,
    /// Settlements at either end of each of `roads`.
    pub(crate) road_ends: Vec<(u16, u16)>,
    /// `tracks[..old_way_count]` are paths to castles, abbeys and ruins.
    pub(crate) old_way_count: usize,
    /// Building index: `bgrid_start[c]..bgrid_start[c + 1]` into `bgrid_ids`
    /// for 64 m cell `c`.
    pub(crate) bgrid_n: usize,
    pub(crate) bgrid_start: Vec<u32>,
    pub(crate) bgrid_ids: Vec<u32>,
    /// The training ground: no battle-scale undulations on the ground.
    pub flat: bool,
}

/// Building index cell size in metres.
pub(crate) const BCELL_M: i64 = 64;

impl World {
    /// The island for these parameters with the default settings.
    pub fn generate(params: WorldParams) -> World {
        World::generate_with(params, GenSettings::default())
    }

    /// The island for these parameters, shaped by the player's settings.
    pub fn generate_with(params: WorldParams, settings: GenSettings) -> World {
        let mut settings = settings;
        settings.clamp();
        let n = (params.size_m / params.spacing_m) as usize + 1;
        let mut w = World {
            params,
            n,
            height_cm: vec![0; n * n],
            ground: vec![Ground::Grass; n * n],
            flow: vec![0; n * n],
            river_w: vec![0; n * n],
            wet: vec![0; n * n],
            road_class: vec![0; n * n],
            lake_id: vec![0; n * n],
            settlements: Vec::new(),
            roads: Vec::new(),
            road_kind: Vec::new(),
            tracks: Vec::new(),
            streets: Vec::new(),
            rivers: Vec::new(),
            lakes: Vec::new(),
            bridges: Vec::new(),
            fords: Vec::new(),
            forts: Vec::new(),
            buildings: Vec::new(),
            farms: Vec::new(),
            herds: Vec::new(),
            settings,
            rock: Vec::new(),
            temp_c10: Vec::new(),
            rain_mm: Vec::new(),
            biome: Vec::new(),
            climate: Climate::default(),
            deposits: Vec::new(),
            history: History::default(),
            harbours: Vec::new(),
            sea_lanes: Vec::new(),
            regions: Vec::new(),
            features: Vec::new(),
            province_id: Vec::new(),
            landform_id: Vec::new(),
            climate_id: Vec::new(),
            ways: Vec::new(),
            road_ends: Vec::new(),
            old_way_count: 0,
            bgrid_n: 0,
            bgrid_start: Vec::new(),
            bgrid_ids: Vec::new(),
            flat: false,
        };
        w.shape();
        w.geology();
        w.climate();
        w.hydrology();
        w.alluvium();
        w.biomes();
        w.classify();
        w.find_deposits();
        w.simulate_history();
        w.build_roads();
        w.natural_fords();
        w.land_use();
        w.place_forts();
        w.find_harbours();
        w.place_buildings();
        w.place_fauna();
        w.index_buildings();
        w.sea_lanes();
        w.regions();
        w.classify_ways();
        w
    }

    #[inline]
    pub fn idx(&self, i: usize, j: usize) -> usize {
        j * self.n + i
    }

    /// Metres from the map corner to the sample.
    pub(crate) fn sample_m(&self, i: usize, j: usize) -> (i64, i64) {
        (i as i64 * self.params.spacing_m, j as i64 * self.params.spacing_m)
    }

    /// Nearest sample to a point in metres.
    pub(crate) fn cell_of(&self, x: i64, y: i64) -> usize {
        let sp = self.params.spacing_m;
        let i = ((x + sp / 2) / sp).clamp(0, self.n as i64 - 1) as usize;
        let j = ((y + sp / 2) / sp).clamp(0, self.n as i64 - 1) as usize;
        self.idx(i, j)
    }

    pub(crate) fn neighbours(&self, i: usize, j: usize) -> impl Iterator<Item = (usize, usize)> + '_ {
        const D: [(i32, i32); 8] = [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)];
        let n = self.n as i32;
        D.iter().filter_map(move |&(dx, dy)| {
            let a = i as i32 + dx;
            let b = j as i32 + dy;
            (a >= 0 && b >= 0 && a < n && b < n).then_some((a as usize, b as usize))
        })
    }

    pub(crate) fn slope_permille(&self, i: usize, j: usize) -> i64 {
        let n = self.n;
        let h = |a: usize, b: usize| self.height_cm[b.min(n - 1) * n + a.min(n - 1)] as i64;
        let dx = h(i + 1, j) - h(i.saturating_sub(1), j);
        let dy = h(i, j + 1) - h(i, j.saturating_sub(1));
        let run = 2 * self.params.spacing_m * 100;
        isqrt(dx * dx + dy * dy) * 1000 / run
    }

    pub fn size_m(&self) -> i64 {
        self.params.size_m
    }

    /// Land area in square kilometres.
    pub fn land_km2(&self) -> i64 {
        let cells = self.height_cm.iter().filter(|&&h| h > 0).count() as i64;
        cells * self.params.spacing_m * self.params.spacing_m / 1_000_000
    }
}

pub(crate) fn isqrt(v: i64) -> i64 {
    if v <= 0 {
        return 0;
    }
    let mut x = (v as f64).sqrt() as i64; // initial guess only
    while x * x > v {
        x -= 1;
    }
    while (x + 1) * (x + 1) <= v {
        x += 1;
    }
    x
}

/// Squared distance from point `p` to segment `a`-`b` (any consistent integer
/// unit) and the projection parameter along it in 0..=1024.
pub(crate) fn seg_dist2(p: (i64, i64), a: (i64, i64), b: (i64, i64)) -> (i64, i64) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let t = if len2 == 0 { 0 } else { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) * 1024 / len2).clamp(0, 1024) };
    let qx = a.0 + dx * t / 1024;
    let qy = a.1 + dy * t / 1024;
    ((p.0 - qx).pow(2) + (p.1 - qy).pow(2), t)
}

/// Unit vector × 1024 along (dx, dy); (1024, 0) for a zero vector.
pub(crate) fn unit1024(dx: i64, dy: i64) -> (i64, i64) {
    let l = isqrt(dx * dx + dy * dy);
    if l == 0 { (1024, 0) } else { (dx * 1024 / l, dy * 1024 / l) }
}

#[cfg(test)]
mod tests;
