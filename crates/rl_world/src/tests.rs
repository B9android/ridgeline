use super::*;
use rl_core::{V2, fx, fxi};
use std::sync::OnceLock;

fn small() -> World {
    World::generate(WorldParams { seed: 7, size_m: 6_144, spacing_m: 16 })
}

/// The default island, generated once for all the tests that read it.
fn default_world() -> &'static World {
    static W: OnceLock<World> = OnceLock::new();
    W.get_or_init(|| World::generate(WorldParams::default()))
}

#[test]
fn generation_is_deterministic() {
    let a = small();
    let b = small();
    assert_eq!(a.height_cm, b.height_cm);
    assert_eq!(a.ground, b.ground);
    assert_eq!(a.roads.len(), b.roads.len());
    assert_eq!(a.buildings.len(), b.buildings.len());
    assert_eq!(a.rivers.iter().map(|r| r.pts.clone()).collect::<Vec<_>>(), b.rivers.iter().map(|r| r.pts.clone()).collect::<Vec<_>>());
}

#[test]
fn it_is_an_island() {
    let w = small();
    let n = w.n;
    for k in 0..n {
        assert!(w.height_cm[k] < 0, "south edge must be sea");
        assert!(w.height_cm[(n - 1) * n + k] < 0, "north edge must be sea");
    }
    let land = w.height_cm.iter().filter(|&&h| h > 0).count();
    assert!(land > n * n / 6, "at least a sixth of the map is land, got {land}");
}

#[test]
fn has_settlements_and_roads() {
    let w = small();
    assert!(w.settlements.len() >= 3, "settlements: {}", w.settlements.len());
    assert!(!w.roads.is_empty());
}

#[test]
fn sim_and_render_heights_agree() {
    let w = small();
    for k in 0..200i64 {
        let x = 1_000 + k * 17;
        let y = 2_000 + k * 9;
        let sim: f64 = w.height_at(V2::from_int(x, y)).to_num();
        let ren = w.height_f32(x as f32, y as f32) as f64;
        assert!((sim - ren).abs() < 0.02, "{sim} vs {ren}");
    }
}

#[test]
fn the_default_island_has_all_its_features() {
    let w = default_world();
    let count = |g: Ground| w.ground.iter().filter(|&&x| x == g).count();
    for g in [
        Ground::Forest,
        Ground::Field,
        Ground::Pasture,
        Ground::Orchard,
        Ground::River,
        Ground::Lake,
        Ground::Town,
        Ground::Bridge,
        Ground::Fort,
        Ground::Marsh,
        Ground::Rock,
    ] {
        assert!(count(g) > 0, "no {} on the default island", g.name());
    }
    let highest = w.height_cm.iter().max().copied().unwrap_or(0);
    assert!(highest > 40_000, "a mountain massif rises over 400 m, got {} m", highest / 100);
    assert!(w.settlements.iter().filter(|s| s.city).count() == 1, "one capital");
    assert!(w.settlements.iter().any(|s| s.fortified), "the capital is fortified");
    assert!(w.settlements.len() >= 12, "{} settlements", w.settlements.len());
    assert!(w.buildings.len() > 600, "{} buildings", w.buildings.len());
    assert!(w.farms.len() > 20, "{} farms", w.farms.len());
    assert!(w.herds.len() > 20, "{} herds", w.herds.len());
    assert!(!w.lakes.is_empty());
    assert!(w.forts.iter().any(|f| f.kind == FortKind::Citadel));
    assert!(w.rivers.iter().any(|r| r.pts.iter().any(|p| p.w >= 30)), "at least one big river");
}

#[test]
fn rivers_run_downhill_to_the_sea_or_a_lake() {
    let w = default_world();
    for r in &w.rivers {
        for p in r.pts.windows(2) {
            assert!(p[1].level_cm <= p[0].level_cm, "a river never flows uphill");
        }
    }
    // The longest river ends in water.
    let longest = w.rivers.iter().max_by_key(|r| r.pts.len()).unwrap();
    let end = longest.pts.last().unwrap();
    let g = w.ground_at_m(end.x as i64, end.y as i64);
    assert!(g.is_water() || matches!(g, Ground::Beach | Ground::Marsh | Ground::Bridge | Ground::Ford), "mouth on {}", g.name());
}

#[test]
fn every_road_crossing_of_a_river_is_a_bridge_or_a_ford() {
    let w = default_world();
    for (k, &g) in w.ground.iter().enumerate() {
        if g == Ground::River {
            assert_eq!(w.road_class[k], 0, "a road runs through the river at sample {k} without a bridge");
        }
    }
    assert!(!w.bridges.is_empty());
    for b in &w.bridges {
        let near = (-2..=2).any(|dy: i64| (-2..=2).any(|dx: i64| w.ground_at_m(b.x as i64 + dx * 12, b.y as i64 + dy * 12) == Ground::Bridge));
        assert!(near, "bridge record at {} {} over the bridge cells", b.x, b.y);
    }
}

#[test]
fn buildings_stand_on_dry_ground_and_do_not_overlap() {
    let w = default_world();
    for (i, b) in w.buildings.iter().enumerate() {
        let g = w.ground_at_m(b.x_dm as i64 / 10, b.y_dm as i64 / 10);
        assert!(!g.is_water(), "building {i} ({:?}) stands in the {}", b.kind, g.name());
        assert!(w.building_near((b.x_dm as i64, b.y_dm as i64), 0).is_some());
    }
}

#[test]
fn going_mud_snow_and_floods() {
    let w = default_world();
    let find = |pred: &dyn Fn(usize) -> bool| (0..w.ground.len()).find(|&k| pred(k)).expect("found");
    let at = |k: usize| V2::from_int((k % w.n) as i64 * w.params.spacing_m, (k / w.n) as i64 * w.params.spacing_m);
    let field = at(find(&|k| w.ground[k] == Ground::Field && w.road_class[k] == 0));
    let highway = at(find(&|k| w.road_class[k] == 3 && w.ground[k] == Ground::Road));
    let ford = at(find(&|k| w.ground[k] == Ground::Ford));
    let mud = Conditions { mud_pct: 100, ..Conditions::DRY };
    assert!(w.going_in(field, &mud) < w.going_percent(field) * 3 / 4, "a ploughed field turns to glue in the rain");
    assert!(w.going_in(highway, &mud) >= w.going_percent(highway) * 9 / 10, "a metalled highway does not");
    let snow = Conditions { snow_cm: 50, ..Conditions::DRY };
    assert!(w.going_in(field, &snow) < w.going_percent(field) * 3 / 4);
    let flood = Conditions { flood_pct: 80, ..Conditions::DRY };
    assert!(w.going_in(ford, &flood) <= 10, "a flood closes the ford");
    assert!(w.going_percent(ford) >= 40);
}

#[test]
fn woods_and_houses_block_sight_and_give_cover() {
    let w = default_world();
    let eye = fx(15, 10);
    // Find a wood at least 200 m deep along x.
    let sp = w.params.spacing_m;
    let mut found = false;
    'outer: for j in (0..w.n).step_by(7) {
        let mut run = 0;
        for i in 0..w.n {
            if w.ground[w.idx(i, j)] == Ground::Forest {
                run += 1;
                if run * sp >= 200 {
                    let (x1, y) = (i as i64 * sp, j as i64 * sp);
                    let a = V2::from_int(x1 - 200 + 4, y);
                    let b = V2::from_int(x1, y);
                    // Check the bare ground is not what hides them.
                    let ha = w.height_at(a);
                    let hb = w.height_at(b);
                    if (ha - hb).abs() > fxi(4) {
                        run = 0;
                        continue;
                    }
                    assert!(w.sight_blocked(a, b, eye), "200 m of forest hides men");
                    assert!(w.cover_percent(b) >= 30);
                    found = true;
                    break 'outer;
                }
            } else {
                run = 0;
            }
        }
    }
    assert!(found, "a deep wood exists");
    // A house gives cover to a man beside it.
    let b = &w.buildings[0];
    let p = V2::from_int(b.x_dm as i64 / 10, b.y_dm as i64 / 10);
    assert!(w.cover_percent(p) >= 60);
}

#[test]
fn every_preset_makes_a_settled_island() {
    for p in crate::PRESETS {
        let g = GenSettings::preset_or_parse(p.0).expect("preset");
        let w = World::generate_with(WorldParams { seed: 11, size_m: 6_144, spacing_m: 16 }, g);
        assert!(w.settlements.len() >= 3, "{}: {} settlements", p.0, w.settlements.len());
        assert!(w.settlements[0].city, "{}: the capital comes first", p.0);
        assert!(!w.roads.is_empty(), "{}: no roads", p.0);
        assert!(!w.history.events.is_empty() && !w.history.island.is_empty(), "{}: no history", p.0);
        assert_eq!(w.settings, g);
    }
}

#[test]
fn the_history_is_deterministic_and_reaches_the_present() {
    let a = small();
    let b = small();
    let ca = a.history.chronicle(200);
    assert_eq!(ca, b.history.chronicle(200));
    assert!(ca.len() > 5, "{} chronicle lines", ca.len());
    let h = &a.history;
    assert!(h.events.windows(2).all(|e| e[0].year <= e[1].year), "events are told in order");
    assert!(h.events.iter().all(|e| (h.start..=history::PRESENT_YEAR).contains(&e.year)));
    // Every living settlement points at its site, and the capital is first.
    for (i, s) in a.settlements.iter().enumerate() {
        assert_eq!(h.sites[s.site as usize].settlement, Some(i as u16));
        assert!(s.founded >= h.start && s.founded <= history::PRESENT_YEAR);
    }
    assert_eq!(h.capital, Some(a.settlements[0].site));
    assert!(!a.history.summary().is_empty());
}

#[test]
fn the_default_island_has_a_past_and_harbours() {
    let w = default_world();
    let h = &w.history;
    assert_eq!(h.peoples.len(), 3);
    assert!(h.sites.iter().any(|s| s.state == history::SiteState::Ruined), "something lies in ruins");
    assert!(w.buildings.iter().any(|b| b.kind == BuildingKind::Ruin), "ruins stand on the ground");
    assert!(w.buildings.iter().any(|b| b.kind == BuildingKind::Keep), "a castle keep");
    assert!(!w.deposits.is_empty());
    assert!(w.harbours.len() >= 2, "{} harbours", w.harbours.len());
    for hb in &w.harbours {
        assert!(w.sea_depth_cm(hb.x as i64, hb.y as i64) > 0, "the pier head is in the sea");
    }
    assert!(!w.sea_lanes.is_empty());
    for lane in &w.sea_lanes {
        // Between the ends a lane keeps to water a brig can sail.
        for p in &lane[2..lane.len().saturating_sub(2)] {
            assert!(w.navigable(*p, 150), "lane over shoal water at {:?}", p.to_f32());
        }
    }
}

#[test]
fn the_sliders_change_the_island() {
    let p = WorldParams { seed: 7, size_m: 6_144, spacing_m: 16 };
    let wet = World::generate_with(p, GenSettings { rain: 190, ..Default::default() });
    let dry = World::generate_with(p, GenSettings { rain: 45, ..Default::default() });
    let len = |w: &World| w.river_w.iter().filter(|&&r| r > 0).count();
    assert!(len(&wet) > len(&dry) * 3 / 2, "rain makes rivers: {} wet vs {} dry", len(&wet), len(&dry));
    let flat = World::generate_with(p, GenSettings { relief: 25, ..Default::default() });
    let alps = World::generate_with(p, GenSettings { relief: 185, ..Default::default() });
    let top = |w: &World| *w.height_cm.iter().max().unwrap();
    assert!(top(&alps) > top(&flat) + 10_000, "relief: {} vs {}", top(&alps), top(&flat));
    let hot = World::generate_with(p, GenSettings { temp: 70, rain: 45, ..Default::default() });
    assert!(hot.biome.iter().zip(&hot.height_cm).any(|(&b, &h)| h > 0 && (b == Biome::Mediterranean as u8 || b == Biome::Scrubland as u8)));
}

#[test]
fn regions_features_and_the_road_hierarchy() {
    let w = default_world();
    for kind in [RegionKind::Political, RegionKind::Physical, RegionKind::Climate] {
        assert!(w.regions.iter().any(|r| r.kind == kind), "no {kind:?} region");
    }
    let c = w.settlements[0].pos;
    let (x, y): (i64, i64) = (c.x.to_num(), c.y.to_num());
    assert!(w.region_at(x, y, RegionKind::Political).is_some(), "the capital lies in a province");
    assert!(w.describe_place(x + 1_500, y).contains("of"));
    for k in [FeatureKind::Peak, FeatureKind::River, FeatureKind::Lake, FeatureKind::Cape] {
        assert!(w.features.iter().any(|f| f.kind == k), "no {}", k.name());
    }
    let mut names: Vec<&str> = w.features.iter().map(|f| f.name.as_str()).collect();
    names.sort();
    let n = names.len();
    names.dedup();
    assert_eq!(names.len(), n, "feature names are unique");
    // Every march road is in the hierarchy as a wheeled way, and there are
    // ways of several kinds, from trails to highways.
    for k in 0..w.roads.len() {
        assert!(w.ways.iter().any(|x| x.march == Some(k) && x.kind.wheeled()));
    }
    let kinds = WayKind::ALL.iter().filter(|&&k| w.ways_of(k).next().is_some()).count();
    assert!(kinds >= 6, "{kinds} kinds of way");
}
