//! The road hierarchy: every way on the island, from the capital's grand
//! road to a shepherd's trail, as one list with its kind, width, surface and
//! (for the great roads) its name and the year it was laid.
//!
//! The march graph the sim uses is unchanged (`World::roads`, classes 2 and
//! 3); this is the finer picture the renderer and anything that wants to put
//! traffic on the roads reads. `Way::march` points back at the march road.

use crate::history::{SiteKind, SiteState};
use crate::{World, isqrt};
use rl_core::V2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum WayKind {
    /// A foot trail to a peak, a waterfall, the old stones.
    Trail,
    /// A path to a ruin, a castle or an abbey.
    Path,
    /// A farm track, two ruts and grass between.
    Track,
    /// A dirt lane between hamlets and villages.
    Lane,
    /// A gravelled road between villages and towns.
    Road,
    /// A cobbled town street.
    Street,
    /// A paved turnpike between towns.
    Paved,
    /// The grand road from the capital: wide, paved and ditched.
    Highway,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Surface {
    /// Trodden earth.
    Earth,
    /// Rutted dirt.
    Dirt,
    /// Gravel and broken stone (macadam).
    Gravel,
    Cobbles,
    /// Dressed setts.
    Setts,
}

impl WayKind {
    pub const ALL: [WayKind; 8] =
        [WayKind::Trail, WayKind::Path, WayKind::Track, WayKind::Lane, WayKind::Road, WayKind::Street, WayKind::Paved, WayKind::Highway];
    pub fn name(self) -> &'static str {
        match self {
            WayKind::Trail => "trail",
            WayKind::Path => "path",
            WayKind::Track => "farm track",
            WayKind::Lane => "dirt lane",
            WayKind::Road => "gravel road",
            WayKind::Street => "cobbled street",
            WayKind::Paved => "paved road",
            WayKind::Highway => "highway",
        }
    }
    /// Carriageway width in metres.
    pub fn width_m(self) -> f32 {
        match self {
            WayKind::Trail => 0.9,
            WayKind::Path => 1.6,
            WayKind::Track => 2.8,
            WayKind::Lane => 3.8,
            WayKind::Road => 5.2,
            WayKind::Street => 5.6,
            WayKind::Paved => 7.0,
            WayKind::Highway => 9.5,
        }
    }
    pub fn surface(self) -> Surface {
        match self {
            WayKind::Trail | WayKind::Path => Surface::Earth,
            WayKind::Track | WayKind::Lane => Surface::Dirt,
            WayKind::Road => Surface::Gravel,
            WayKind::Street => Surface::Cobbles,
            WayKind::Paved | WayKind::Highway => Surface::Setts,
        }
    }
    /// Wheeled traffic can use it (carts, wagons, guns).
    pub fn wheeled(self) -> bool {
        self >= WayKind::Track
    }
    /// What kind of traffic it carries, for the renderer: walkers per km
    /// and carts per km on an ordinary day.
    pub fn traffic_per_km(self) -> (f32, f32) {
        match self {
            WayKind::Trail => (0.3, 0.0),
            WayKind::Path => (0.8, 0.0),
            WayKind::Track => (1.0, 0.4),
            WayKind::Lane => (2.0, 0.8),
            WayKind::Road => (4.0, 1.6),
            WayKind::Street => (14.0, 3.0),
            WayKind::Paved => (6.0, 3.0),
            WayKind::Highway => (9.0, 5.0),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Way {
    /// Centre line, metres.
    pub pts: Vec<V2>,
    pub kind: WayKind,
    /// The great roads have names ("the Myrida Road").
    pub name: Option<String>,
    /// Year it was laid, when history says.
    pub built: Option<i32>,
    /// Index into `World::roads` if the armies march on it.
    pub march: Option<usize>,
    /// Settlements at its ends (index into `World::settlements`), if any.
    pub ends: (Option<u16>, Option<u16>),
}

impl Way {
    pub fn length_m(&self) -> f32 {
        self.pts.windows(2).map(|w| w[1].dist(w[0]).to_num::<f32>()).sum()
    }
}

impl World {
    /// Sort every road, track, street and trail into the hierarchy.
    pub(crate) fn classify_ways(&mut self) {
        let mut ways = Vec::new();
        let roads_setting = self.settings.roads;
        let city = self.settlements.iter().position(|s| s.city);
        for (k, pts) in self.roads.iter().enumerate() {
            let class = self.road_kind.get(k).copied().unwrap_or(2);
            let (a, b) = self.road_ends.get(k).copied().unwrap_or((u16::MAX, u16::MAX));
            let rank = |i: u16| self.settlements.get(i as usize).map_or(3, |s| s.rank);
            let from_city = city.is_some_and(|c| c as u16 == a || c as u16 == b);
            let kind = if class >= 3 {
                if from_city && roads_setting >= 100 { WayKind::Highway } else if roads_setting >= 70 { WayKind::Paved } else { WayKind::Road }
            } else if rank(a).max(rank(b)) <= 1 && roads_setting >= 60 {
                WayKind::Road
            } else {
                WayKind::Lane
            };
            // The year the road was laid, from the chronicle of routes.
            let sa = self.settlements.get(a as usize).map(|s| s.site);
            let sb = self.settlements.get(b as usize).map(|s| s.site);
            let built = self.history.routes.iter().find(|r| (Some(r.a), Some(r.b)) == (sa, sb) || (Some(r.b), Some(r.a)) == (sa, sb)).map(|r| r.built);
            let name = if kind >= WayKind::Paved {
                // Named for the far end, seen from the bigger town.
                let far = if rank(a) <= rank(b) && !(from_city && city == Some(b as usize)) { b } else { a };
                self.settlements.get(far as usize).map(|s| format!("the {} Road", s.name))
            } else {
                None
            };
            ways.push(Way { pts: pts.clone(), kind, name, built, march: Some(k), ends: (Some(a).filter(|&x| x != u16::MAX), Some(b).filter(|&x| x != u16::MAX)) });
        }
        for (k, pts) in self.tracks.iter().enumerate() {
            let kind = if k < self.old_way_count { WayKind::Path } else { WayKind::Track };
            ways.push(Way { pts: pts.clone(), kind, name: None, built: None, march: None, ends: (None, None) });
        }
        for pts in &self.streets {
            ways.push(Way { pts: pts.clone(), kind: WayKind::Street, name: None, built: None, march: None, ends: (None, None) });
        }
        // Trails to the landmarks, from the nearest place.
        let c = (64 / self.params.spacing_m).max(1) as usize;
        let mut trails = Vec::new();
        let mut targets: Vec<(i64, i64)> = self.features.iter().filter(|f| f.kind.is_landmark()).map(|f| (f.x as i64, f.y as i64)).collect();
        // Living castles and abbeys keep their paths; ruins on the hills get a trail.
        for s in &self.history.sites {
            if s.kind != SiteKind::Settlement && s.state == SiteState::Ruined {
                targets.push((s.x as i64, s.y as i64));
            }
        }
        for (x, y) in targets {
            let Some(from) = self.nearest_way_point(&ways, x, y) else { continue };
            let d = isqrt((from.0 - x).pow(2) + (from.1 - y).pow(2));
            if !(60..3_500).contains(&d) {
                continue;
            }
            if let Some(path) = self.astar(from, (x, y), c) {
                trails.push(Way { pts: path.iter().map(|&(a, b)| V2::from_int(a, b)).collect(), kind: WayKind::Trail, name: None, built: None, march: None, ends: (None, None) });
            }
        }
        ways.extend(trails);
        ways.sort_by_key(|w| std::cmp::Reverse(w.kind));
        self.ways = ways;
    }

    fn nearest_way_point(&self, ways: &[Way], x: i64, y: i64) -> Option<(i64, i64)> {
        let mut best: Option<(i64, (i64, i64))> = None;
        for w in ways.iter().filter(|w| w.kind >= WayKind::Track) {
            for p in w.pts.iter().step_by(2) {
                let q: (i64, i64) = (p.x.to_num(), p.y.to_num());
                let d = (q.0 - x).pow(2) + (q.1 - y).pow(2);
                if best.is_none_or(|b| d < b.0) {
                    best = Some((d, q));
                }
            }
        }
        best.map(|b| b.1)
    }

    /// Ways of a kind (for the renderer and road traffic).
    pub fn ways_of(&self, kind: WayKind) -> impl Iterator<Item = &Way> {
        self.ways.iter().filter(move |w| w.kind == kind)
    }
}
