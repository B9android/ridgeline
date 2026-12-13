//! The training ground: a small hand-laid map for testing units and
//! mechanics, not an island to campaign on.
//!
//! Four kilometres square, level grass at 20 m above the sea, ringed by a
//! strip of sea. On it, laid out where a drill can find them:
//!
//! - the **parade ground**: open level grass round the middle;
//! - a round **pond**, 240 m across, north of the parade ground;
//! - a **river**, 24 m wide and too deep to wade, running north and south
//!   along the east side, with a stone **bridge** carrying a road over it
//!   in the south and a shallow **ford** in the north;
//! - a square **wood** in the west, to march and fight through;
//! - a strip of **ploughland** and one of **marsh** in the south-west, for
//!   going.
//!
//! No towns, no roads but the one over the bridge, no hills: nothing a drill
//! does not ask for. Everything is integer maths and fixed, so the same map
//! comes back every time (saves of a drill rebuild it by name).

use crate::{Bridge, Ford, Ground, Lake, River, RiverPt, World, WorldParams};
use rl_core::V2;

/// Side of the training ground, metres.
pub const SIZE_M: i64 = 4096;
/// Ground level, centimetres above the sea.
pub const LEVEL_CM: i32 = 2000;
/// Width of the sea round the edge, metres.
const SEA_M: i64 = 192;

/// Where the features are, metres from the south-west corner.
pub const POND: (i64, i64, i64) = (2048, 2720, 120); // centre x, y, radius
pub const RIVER_X: i64 = 3200;
pub const RIVER_W: i64 = 24;
pub const BRIDGE_Y: i64 = 1600;
pub const FORD_Y: i64 = 2600;
pub const WOOD: (i64, i64, i64, i64) = (640, 2240, 1120, 2880); // x0, y0, x1, y1
pub const FIELDS: (i64, i64, i64, i64) = (640, 640, 1280, 1120);
pub const MARSH: (i64, i64, i64, i64) = (1408, 640, 1792, 1024);

impl World {
    /// The training ground (see the module docs).
    pub fn training_ground() -> World {
        // Generate a small island for every per-cell layer the queries and
        // the renderer read, then lay the training ground over it.
        let params = WorldParams { seed: 1, size_m: SIZE_M, spacing_m: 16 };
        let mut w = World::generate(params);
        let n = w.n;
        let sp = w.params.spacing_m;
        w.settlements.clear();
        w.roads.clear();
        w.road_kind.clear();
        w.tracks.clear();
        w.streets.clear();
        w.rivers.clear();
        w.lakes.clear();
        w.bridges.clear();
        w.fords.clear();
        w.forts.clear();
        w.buildings.clear();
        w.farms.clear();
        w.herds.clear();
        w.deposits.clear();
        w.harbours.clear();
        w.sea_lanes.clear();
        w.regions.clear();
        w.features.clear();
        w.ways.clear();
        w.road_ends.clear();
        w.old_way_count = 0;
        w.history = Default::default();
        w.flat = true;
        for v in [&mut w.province_id] {
            v.iter_mut().for_each(|x| *x = 0);
        }
        for v in [&mut w.landform_id, &mut w.climate_id] {
            v.iter_mut().for_each(|x| *x = 0);
        }
        let inside = |a: i64, (x0, y0, x1, y1): (i64, i64, i64, i64), b: i64| a >= x0 && a <= x1 && b >= y0 && b <= y1;
        for j in 0..n {
            for i in 0..n {
                let k = w.idx(i, j);
                let (x, y) = (i as i64 * sp, j as i64 * sp);
                let edge = x.min(y).min(SIZE_M - x).min(SIZE_M - y);
                w.flow[k] = 0;
                w.river_w[k] = 0;
                w.road_class[k] = 0;
                w.lake_id[k] = 0;
                w.wet[k] = 40;
                if edge < SEA_M {
                    w.ground[k] = Ground::Sea;
                    w.height_cm[k] = -400;
                    continue;
                }
                // A beach, then level grass: the shore rises over 32 m.
                w.height_cm[k] = if edge < SEA_M + 32 { (LEVEL_CM as i64 * (edge - SEA_M) / 32) as i32 } else { LEVEL_CM };
                w.ground[k] = if edge < SEA_M + 32 {
                    Ground::Beach
                } else if inside(x, WOOD, y) {
                    Ground::Forest
                } else if inside(x, FIELDS, y) {
                    Ground::Field
                } else if inside(x, MARSH, y) {
                    w.wet[k] = 220;
                    Ground::Marsh
                } else {
                    Ground::Grass
                };
                let (px, py, pr) = POND;
                let d2 = (x - px).pow(2) + (y - py).pow(2);
                if d2 <= pr * pr {
                    w.ground[k] = Ground::Lake;
                    w.lake_id[k] = 1;
                    // Deepest in the middle: 3 m.
                    w.height_cm[k] = LEVEL_CM - 60 - (300 * (pr * pr - d2) / (pr * pr)) as i32;
                }
                if (x - RIVER_X).abs() <= RIVER_W / 2 {
                    w.ground[k] = if (y - FORD_Y).abs() <= 24 { Ground::Ford } else { Ground::River };
                    w.river_w[k] = if w.ground[k] == Ground::Ford { 6 } else { RIVER_W as u8 };
                    w.height_cm[k] = if w.ground[k] == Ground::Ford { LEVEL_CM - 140 } else { LEVEL_CM - 350 };
                    w.wet[k] = 255;
                }
                // The road: west to east over the bridge.
                if (y - BRIDGE_Y).abs() <= 8 && x >= RIVER_X - 700 && x <= RIVER_X + 500 {
                    w.road_class[k] = 2;
                    if (x - RIVER_X).abs() <= RIVER_W / 2 + 8 {
                        w.ground[k] = Ground::Bridge;
                    }
                }
            }
        }
        let (px, py, pr) = POND;
        w.lakes.push(Lake { level_cm: LEVEL_CM - 50, cx: px as i32, cy: py as i32, cells: (314 * pr * pr / 100 / (sp * sp)) as u32 });
        let level = LEVEL_CM - 100;
        w.rivers.push(River {
            pts: (0..=((SIZE_M - 2 * SEA_M) / 64))
                .map(|s| RiverPt { x: RIVER_X as i32, y: (SIZE_M - SEA_M - s * 64) as i32, w: RIVER_W as u16, level_cm: level })
                .collect(),
        });
        w.bridges.push(Bridge {
            x: RIVER_X as i32,
            y: BRIDGE_Y as i32,
            dx: 1024,
            dy: 0,
            len_m: RIVER_W as i32 + 16,
            width_m: 6,
            stone: true,
            deck_cm: LEVEL_CM + 100,
        });
        w.fords.push(Ford { x: RIVER_X as i32, y: FORD_Y as i32, dx: 1024, dy: 0, len_m: RIVER_W as i32 + 8 });
        w.roads.push(vec![V2::from_int(RIVER_X - 700, BRIDGE_Y), V2::from_int(RIVER_X + 500, BRIDGE_Y)]);
        w.road_kind.push(2);
        w.road_ends.push((0, 0));
        w.index_buildings();
        w
    }

    /// Whether this is the training ground rather than a generated island.
    pub fn is_training_ground(&self) -> bool {
        self.flat
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_training_ground_is_laid_out() {
        let w = World::training_ground();
        let at = |x: i64, y: i64| w.ground_at(V2::from_int(x, y));
        assert_eq!(at(2048, 2048), Ground::Grass);
        assert_eq!(at(POND.0, POND.1), Ground::Lake);
        assert_eq!(at(RIVER_X, 1000), Ground::River);
        assert_eq!(at(RIVER_X, BRIDGE_Y), Ground::Bridge);
        assert_eq!(at(RIVER_X, FORD_Y), Ground::Ford);
        assert_eq!(at(800, 2500), Ground::Forest);
        assert_eq!(at(50, 2048), Ground::Sea);
        // The river is too deep to wade; the ford and the bridge are not.
        assert!(w.going_percent(V2::from_int(RIVER_X, 1000)) <= 20);
        assert!(w.going_percent(V2::from_int(RIVER_X, FORD_Y)) >= 40);
        assert!(w.going_percent(V2::from_int(RIVER_X, BRIDGE_Y)) >= 100);
        // Level: the parade ground is flat.
        assert_eq!(w.height_at(V2::from_int(1600, 1600)), w.height_at(V2::from_int(2400, 2000)));
        assert!(w.is_training_ground());
        assert!(w.settlements.is_empty() && w.buildings.is_empty());
    }
}
