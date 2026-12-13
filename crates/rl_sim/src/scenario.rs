//! Scenarios: how a battle starts. A scenario is a pure function of the world
//! and its parameters, so a replay is `scenario + command log`.

use crate::{Army, ClockParams, Command, Formation, Side, Sim};
use rl_core::{Fx, ONE, V2, ZERO, fx, fxi};
use rl_rules::{Loadout, WorkKind};
use rl_world::{World, WorldParams};
use std::sync::Arc;

/// Doctrine budget for the skeleton armies.
pub const SKELETON_BUDGET: u32 = 6;

/// A French brigade advancing in column toward two Allied battalions in line,
/// who are digging a trench and a battery epaulement. Each side has a
/// different doctrine path, so the same men fight differently.
pub fn skeleton(world: Arc<World>) -> Sim {
    let french = Loadout::new(&["drill_quickstep", "drill_square", "eng_sappers", "eng_redoubts"], SKELETON_BUDGET)
        .expect("valid French loadout");
    let allied = Loadout::new(&["drill_quickstep", "drill_two_rank", "art_emplacements"], SKELETON_BUDGET)
        .expect("valid Allied loadout");
    let armies = [
        Army { name: "French Corps".into(), rules: french.rules(), loadout: french },
        Army { name: "Allied Corps".into(), rules: allied.rules(), loadout: allied },
    ];
    let mut sim = Sim::new(
        world.clone(),
        ClockParams { start_s: 6 * 3600 + 30 * 60, day_of_year: 169, latitude_e2: 5068 },
        armies,
    );
    let (site, dir) = world.battle_site();
    let right = V2::local_to_world(dir, ONE, ZERO);
    for k in 0..3i64 {
        let p = site + right.scale(fxi((k - 1) * 230)) - dir.scale(fxi(60));
        let id = sim.add_battalion(Side::French, &format!("{}e de Ligne", 18 + k), p, dir, Formation::Column, 6, 100);
        sim.apply(Command::MoveTo { bn: id, to: p + dir.scale(fxi(260)) }).expect("move");
    }
    for k in 0..2i64 {
        let p = site + right.scale(fxi((k * 2 - 1) * 170)) + dir.scale(fxi(520));
        let id = sim.add_battalion(Side::Allied, ["1/52nd Foot", "2/95th Foot"][k as usize], p, -dir, Formation::Line, 8, 70);
        // Each Allied battalion entrenches where it stands.
        let kind = if k == 0 { WorkKind::Trench } else { WorkKind::Battery };
        let w = sim.works.len() as u32;
        if sim.apply(Command::PlaceWork { side: Side::Allied, kind, pos: p - dir.scale(fxi(12)), facing: -dir }).is_ok() {
            sim.apply(Command::Dig { bn: id, work: w }).expect("dig");
        }
    }
    sim
}

pub fn skeleton_world(params: WorldParams) -> Sim {
    skeleton(Arc::new(World::generate(params)))
}

/// Two equal battalions of an undrilled baseline army, `gap` metres apart,
/// facing each other and halted: French in `french`, Allied in `allied`.
/// Used by the M1 exit test and `rl_cli duel`.
///
/// With `assault`, the Allied battalion is ordered through the French
/// position: it must close under fire and win the shock to carry it.
pub fn duel(world: Arc<World>, seed: u64, french: Formation, allied: Formation, gap: i64, assault: bool) -> Sim {
    let base = Loadout::new(&[], 0).expect("empty loadout");
    let armies = [
        Army { name: "French".into(), rules: base.rules(), loadout: base.clone() },
        Army { name: "Allied".into(), rules: base.rules(), loadout: base },
    ];
    let sim = Sim::new(world.clone(), ClockParams { start_s: 10 * 3600, day_of_year: 169, latitude_e2: 5068 }, armies)
        .with_seed(seed);
    let (site, dir) = open_ground(&world, 600);
    duel_at(sim, site, dir, french, allied, gap, assault)
}

/// The duel on a given stretch of ground.
pub fn duel_at(mut sim: Sim, site: V2, dir: V2, french: Formation, allied: Formation, gap: i64, assault: bool) -> Sim {
    sim.add_battalion(Side::French, "French", site, dir, french, 6, 100);
    let b = sim.add_battalion(Side::Allied, "Allied", site + dir.scale(fxi(gap)), -dir, allied, 6, 100);
    if assault {
        sim.apply(Command::MoveTo { bn: b, to: site - dir.scale(fxi(20)) }).expect("valid order");
    }
    sim
}

/// Run until one side breaks or `max_s` seconds pass; the side left holding
/// the field, if any.
pub fn fight(sim: &mut Sim, max_s: i64) -> Option<Side> {
    for _ in 0..max_s * crate::TICKS_PER_SEC {
        sim.step();
        let (f, a) = (sim.side_broken(Side::French), sim.side_broken(Side::Allied));
        if f || a {
            return match (f, a) {
                (true, false) => Some(Side::Allied),
                (false, true) => Some(Side::French),
                _ => None,
            };
        }
    }
    None
}

/// A stretch of open ground `len` metres long for test battles: no wood,
/// water, marsh or town on it, and each end in sight of the other over the
/// heightfield. Prefers hard ground (ploughland swallows round shot), then
/// the place nearest the battle site.
pub fn open_ground(world: &World, len: i64) -> (V2, V2) {
    let (site, dir) = world.battle_site();
    let ranked = open_ground_ranked(world, len);
    (ranked.first().map_or(site, |c| c.3), dir)
}

/// Every candidate stretch for `open_ground`: (soft samples, rise in 2 m
/// steps over 300 m, distance from the battle site, start), best first.
pub fn open_ground_ranked(world: &World, len: i64) -> Vec<(i64, i64, Fx, V2)> {
    use rl_world::Ground;
    let mut out = Vec::new();
    let (site, dir) = world.battle_site();
    let right = V2::local_to_world(dir, ONE, ZERO);
    let size = world.size_m();
    for gy in (400..size - 400 - len).step_by(150) {
        for gx in (400..size - 400).step_by(150) {
            let a = V2::from_int(gx, gy);
            let b = a + dir.scale(fxi(len));
            let (ha, hb) = (world.height_at(a) + fx(15, 10), world.height_at(b) + fx(15, 10));
            let mut soft = 0;
            // terrain: every 5 m, so a 12 m brook cannot hide between samples;
            // soft ground still counts once per 25 m.
            let ok = (0..=len / 5).all(|i| {
                let t = fx(i * 5, len);
                let p = a + (b - a).scale(t);
                let g = world.ground_at(p);
                soft += (i % 5 == 0 && matches!(g, Ground::Field | Ground::Beach)) as i64;
                // terrain: pasture is open grass too; nothing may stand within 40 m.
                matches!(g, Ground::Grass | Ground::Road | Ground::Field | Ground::Beach | Ground::Pasture)
                    && world.building_near((p.x.to_num::<i64>() * 10, p.y.to_num::<i64>() * 10), 400).is_none()
                    && world.height_at(p) < ha + (hb - ha) * t - fx(3, 10)
            }) && !world.sight_blocked(a, b, fx(15, 10))
                // history: islands now have bays and inlets; the armies either
                // side of the stretch must stand on dry land too.
                && (-1..=(len + 100) / 150).all(|i| {
                    (-3..=3i64).all(|j| {
                        let p = a + dir.scale(fxi(i * 150)) + right.scale(fxi(j * 150));
                        !matches!(world.ground_at(p), Ground::Sea | Ground::Lake | Ground::River | Ground::Marsh | Ground::Swamp)
                    })
                })
                // terrain: every test gap must see over the bare ground as `Sim::line_of_sight` does.
                && [100i64, 150, 200, 300].iter().all(|&g| bare_sight(world, a, a + dir.scale(fxi(g))));
            // terrain: the island has real hills now; prefer level ground
            // (rise over the first 300 m, in 2 m steps) so neither side fights uphill.
            // history: islands now have long slopes, so measure both halves of the stretch.
            let mid = world.height_at(a + dir.scale(fxi(300)));
            let rise: i64 = ((mid - world.height_at(a)).abs().max((world.height_at(b) - mid).abs()) / fxi(2)).to_num();
            if ok {
                out.push((soft, rise, a.dist(site), a));
            }
        }
    }
    // Level ground matters most (within 10 m over 300 m is level enough), then hard ground.
    out.sort_by_key(|c| (c.1.max(5) * 4 + c.0, c.2));
    out
}

/// `Sim::line_of_sight` over the bare heightfield (eyes 1.5 m up, 0.5 m slack).
fn bare_sight(world: &World, a: V2, b: V2) -> bool {
    let eye = fx(15, 10);
    let (ha, hb) = (world.height_at(a) + eye, world.height_at(b) + eye);
    (1..8).all(|i| {
        let t = fx(i, 8);
        world.height_at(a + (b - a).scale(t)) <= ha + (hb - ha) * t + fx(5, 10)
    })
}

fn baseline_armies() -> [Army; 2] {
    let base = Loadout::new(&[], 0).expect("empty loadout");
    [
        Army { name: "French".into(), rules: base.rules(), loadout: base.clone() },
        Army { name: "Allied".into(), rules: base.rules(), loadout: base },
    ]
}

fn bare(world: &Arc<World>, seed: u64) -> Sim {
    Sim::new(world.clone(), ClockParams { start_s: 10 * 3600, day_of_year: 169, latitude_e2: 5068 }, baseline_armies())
        .with_seed(seed)
}

/// A French battalion in `formation`, halted, under the fire of a 6-gun
/// Allied battery `range` metres off. M2 exit test: squares suffer.
pub fn guns_vs(world: Arc<World>, seed: u64, formation: Formation, range: i64) -> Sim {
    let site = open_ground(&world, 600).0;
    guns_vs_at(world, seed, formation, range, site)
}

/// `guns_vs` with the infantry at `site`.
pub fn guns_vs_at(world: Arc<World>, seed: u64, formation: Formation, range: i64, site: V2) -> Sim {
    let mut sim = bare(&world, seed);
    let dir = world.battle_site().1;
    sim.add_battalion(Side::French, "French", site, dir, formation, 6, 100);
    sim.add_unit(Side::Allied, crate::Arm::Artillery, "Allied battery", site + dir.scale(fxi(range)), -dir, Formation::Line, 6, 8);
    sim
}

/// A French battalion in `formation`, halted, charged by an Allied cavalry
/// regiment of four squadrons from 420 m off its flank. M2 exit test:
/// squares hold.
pub fn cavalry_vs(world: Arc<World>, seed: u64, formation: Formation) -> Sim {
    let mut sim = bare(&world, seed);
    let (site, dir) = open_ground(&world, 600);
    let right = V2::local_to_world(dir, ONE, ZERO);
    let inf = sim.add_battalion(Side::French, "French", site, dir, formation, 6, 100);
    // The horse waits off the infantry's right, out of musket shot.
    let off = site + dir.scale(fxi(60)) + right.scale(fxi(420));
    let cav = sim.add_unit(Side::Allied, crate::Arm::Cavalry, "Allied horse", off, -right, Formation::Line, 4, 120);
    sim.apply(Command::Charge { bn: cav, target: inf }).expect("valid charge");
    sim
}

/// M3: a brigade of two battalions holds a line; a brigade of four (twice
/// its number) attacks it from 700 m. Both are run by officer brains through
/// couriers and belief. With `dug_in`, the defenders stand behind finished
/// trenches along their whole front.
pub fn assault_on_works(world: Arc<World>, seed: u64, dug_in: bool) -> Sim {
    let mut sim = bare(&world, seed);
    let (site, dir) = open_ground(&world, 800);
    let right = V2::local_to_world(dir, ONE, ZERO);
    let mut rng = rl_core::Rng::new(rl_core::stream_seed(seed, rl_core::Stream::Scenario, 3));

    // Defenders, already in line on their position.
    let frontage = crate::SlotParams::new(sim.rules(Side::Allied), 6, 100).line_frontage();
    let mut defenders = Vec::new();
    let mut works = Vec::new();
    for k in 0..2i64 {
        let slot = site + right.scale((frontage + fxi(30)) * (fxi(2 * k - 1) / fxi(2)));
        let id = sim.add_battalion(Side::Allied, ["1st Foot", "2nd Foot"][k as usize], slot, dir, Formation::Line, 6, 100);
        defenders.push(id);
        let mut mine = Vec::new();
        if dug_in {
            let count = (frontage / fxi(20)).to_num::<i64>().max(1);
            for i in 0..count {
                let along = fxi(20) * fxi(i) - frontage / fxi(2) + fxi(10);
                mine.push(sim.add_finished_work(Side::Allied, WorkKind::Trench, slot + right.scale(along) + dir.scale(fxi(4)), dir));
            }
        }
        works.push(mine);
    }
    let hq = sim.add_officer(Side::Allied, "Col. Hale", site - dir.scale(fxi(60)), defenders, fx(3, 10), fx(5, 10), 30);
    sim.officers[hq as usize].works = works;
    sim.apply(Command::SetIntent { officer: hq, intent: crate::Intent::Hold { at: site, facing: dir, dig: false } })
        .expect("intent");

    // Attackers: four battalions in column, 700 m off.
    let start = site + dir.scale(fxi(700));
    let mut attackers = Vec::new();
    for k in 0..4i64 {
        let p = start + right.scale(fxi(140) * (fxi(2 * k - 3) / fxi(2)));
        attackers.push(sim.add_battalion(Side::French, &format!("{}e Léger", 6 + k), p, -dir, Formation::Column, 6, 100));
    }
    let aggression = fx(2, 10) + rng.unit() * fx(7, 10);
    let caution = rng.unit() * fx(6, 10);
    let general = sim.add_officer(Side::French, "Gen. Morand", start + dir.scale(fxi(80)), attackers, aggression, caution, 30);
    sim.apply(Command::SetIntent { officer: general, intent: crate::Intent::Attack { objective: site } }).expect("intent");
    sim
}

/// Run an assault until one side breaks or `max_s` passes. True if the
/// defenders (Allied) still hold the field.
pub fn defenders_hold(sim: &mut Sim, max_s: i64) -> bool {
    fight(sim, max_s) != Some(Side::French)
}

/// The playable battle: the French (the player) come on against an Allied
/// brigade half dug in on open ground. Both sides have a battery and a
/// cavalry regiment. The Allied colonel's brain holds the line; the French
/// general waits for the player's intent (or `auto` attacks at once).
pub fn battle(world: Arc<World>, auto: bool) -> Sim {
    use crate::Arm;
    let french = Loadout::new(&["drill_quickstep", "drill_square", "eng_sappers", "eng_redoubts"], SKELETON_BUDGET)
        .expect("valid French loadout");
    let allied = Loadout::new(&["drill_quickstep", "drill_two_rank", "art_emplacements"], SKELETON_BUDGET)
        .expect("valid Allied loadout");
    let armies = [
        Army { name: "French Corps".into(), rules: french.rules(), loadout: french },
        Army { name: "Allied Corps".into(), rules: allied.rules(), loadout: allied },
    ];
    let mut sim = Sim::new(world.clone(), ClockParams { start_s: 9 * 3600, day_of_year: 169, latitude_e2: 5068 }, armies);
    let (site, dir) = open_ground(&world, 900);
    let right = V2::local_to_world(dir, ONE, ZERO);

    // Allied line: two battalions, the right one behind finished trenches.
    let frontage = crate::SlotParams::new(sim.rules(Side::Allied), 8, 70).line_frontage();
    let mut defenders = Vec::new();
    let mut works = Vec::new();
    for k in 0..2i64 {
        let slot = site + right.scale((frontage + fxi(30)) * (fxi(2 * k - 1) / fxi(2)));
        let id = sim.add_battalion(Side::Allied, ["1/52nd Foot", "2/95th Foot"][k as usize], slot, dir, Formation::Line, 8, 70);
        defenders.push(id);
        let mut mine = Vec::new();
        if k == 1 {
            let count = (frontage / fxi(20)).to_num::<i64>();
            for i in 0..count {
                let along = fxi(20) * fxi(i) - frontage / fxi(2) + fxi(10);
                mine.push(sim.add_finished_work(Side::Allied, WorkKind::Trench, slot + right.scale(along) + dir.scale(fxi(4)), dir));
            }
        }
        works.push(mine);
    }
    let gun_spot = site - right.scale(frontage + fxi(80)) + dir.scale(fxi(10));
    let battery = sim.add_unit(Side::Allied, Arm::Artillery, "Allied 9-pdrs", gun_spot, dir, Formation::Line, 6, 8);
    sim.add_finished_work(Side::Allied, WorkKind::Battery, gun_spot + dir.scale(fxi(6)), dir);
    let horse = sim.add_unit(Side::Allied, Arm::Cavalry, "Royal Dragoons", site - dir.scale(fxi(260)), dir, Formation::Line, 2, 100);
    let col = sim.add_officer(Side::Allied, "Col. Hale", site - dir.scale(fxi(60)), defenders, fx(3, 10), fx(5, 10), 30);
    sim.officers[col as usize].works = works;
    let _ = (battery, horse);
    sim.apply(Command::SetIntent { officer: col, intent: crate::Intent::Hold { at: site, facing: dir, dig: false } }).expect("intent");

    // French: four battalions in column, a battery and hussars, 800 m off.
    let start = site + dir.scale(fxi(800));
    let mut attackers = Vec::new();
    for k in 0..4i64 {
        let p = start + right.scale(fxi(150) * (fxi(2 * k - 3) / fxi(2)));
        attackers.push(sim.add_battalion(Side::French, &format!("{}e de Ligne", 18 + k), p, -dir, Formation::Column, 6, 100));
    }
    sim.add_unit(Side::French, Arm::Artillery, "French 8-pdrs", start + right.scale(fxi(380)) - dir.scale(fxi(40)), -dir, Formation::Line, 6, 8);
    sim.add_unit(Side::French, Arm::Cavalry, "5e Hussards", start - right.scale(fxi(420)), -dir, Formation::Line, 3, 100);
    let general = sim.add_officer(Side::French, "Gen. Morand", start + dir.scale(fxi(90)), attackers, fx(6, 10), fx(4, 10), 20);
    if auto {
        sim.apply(Command::SetIntent { officer: general, intent: crate::Intent::Attack { objective: site } }).expect("intent");
    }
    // M7: each side a nation of this world, dressed and officered by it.
    sim.dress(None);
    sim
}

/// `battle`, with reserve battalions added behind both lines until about
/// `men` soldiers stand on the field. For scale tests of the renderer and sim.
pub fn grand_battle(world: Arc<World>, auto: bool, men: u32) -> Sim {
    let mut sim = battle(world.clone(), auto);
    let (site, dir) = open_ground(&world, 900);
    let right = V2::local_to_world(dir, ONE, ZERO);
    let start = site + dir.scale(fxi(800));
    let mut k = 0i64;
    while (sim.soldiers.len() as u32) < men {
        let row = k / 8;
        let col = (k / 2) % 4;
        let across = right.scale(fxi(170) * (fxi(2 * col - 3) / fxi(2)));
        if k % 2 == 0 {
            let p = site - dir.scale(fxi(420 + 120 * row)) + across;
            sim.add_battalion(Side::Allied, &format!("Reserve {} Foot", k / 2 + 1), p, dir, Formation::Column, 6, 100);
        } else {
            let p = start + dir.scale(fxi(260 + 120 * row)) + across;
            sim.add_battalion(Side::French, &format!("{}e de Ligne", 22 + k / 2), p, -dir, Formation::Column, 6, 100);
        }
        k += 1;
    }
    sim
}


/// The two settlements joined by the longest road route (lowest indices on ties).
pub fn longest_road(sim: &Sim) -> Option<(V2, V2, crate::roads::Route)> {
    longest_road_within(sim, i64::MAX / 4)
}

/// `longest_road` among routes at most `stretch_pct` per cent as long as the
/// crow flies. history: the island's roads now wind round bays and hills;
/// a meeting engagement wants a fairly direct road, not a tour of the coast.
pub fn longest_direct_road(sim: &Sim) -> Option<(V2, V2, crate::roads::Route)> {
    longest_road_within(sim, 150)
}

fn longest_road_within(sim: &Sim, stretch_pct: i64) -> Option<(V2, V2, crate::roads::Route)> {
    let towns = &sim.world.settlements;
    let mut best: Option<(Fx, usize, usize, crate::roads::Route)> = None;
    for i in 0..towns.len() {
        for j in i + 1..towns.len() {
            if let Some(r) = sim.roads.route(towns[i].pos, towns[j].pos)
                && r.length().to_num::<i64>() * 100 <= towns[i].pos.dist(towns[j].pos).to_num::<i64>().saturating_mul(stretch_pct)
                && best.as_ref().is_none_or(|b| r.length() > b.0)
            {
                best = Some((r.length(), i, j, r));
            }
        }
    }
    best.map(|(_, i, j, r)| (towns[i].pos, towns[j].pos, r))
}

/// Nudge `p` toward `anchor` until it stands on ground men can cross.
fn on_land(sim: &Sim, mut p: V2, anchor: V2) -> V2 {
    for _ in 0..8 {
        if sim.world.going_percent(p) >= 45 {
            return p;
        }
        p = p + (anchor - p).scale(fx(1, 2));
    }
    anchor
}

/// One corps' order of march: (arm, name, companies, men per company).
fn corps_order(side: Side, divisions: u32, bns_per_div: u32) -> Vec<(crate::Arm, String, u32, u32)> {
    use crate::Arm;
    let mut out = Vec::new();
    let (foot, guns, horse) = match side {
        Side::French => ("e Ligne", "French 8-pdrs", "e Chasseurs"),
        Side::Allied => (" Foot", "Allied 9-pdrs", " Light Dragoons"),
    };
    out.push((Arm::Cavalry, format!("1{horse}"), 4, 100));
    let mut n = 1;
    for d in 0..divisions {
        for _ in 0..bns_per_div {
            let name = match side {
                Side::French => format!("{}{foot}", 10 + n),
                Side::Allied => format!("{}/{}{foot}", 1 + n % 2, 20 + n),
            };
            out.push((Arm::Infantry, name, 6, 100));
            n += 1;
        }
        out.push((Arm::Artillery, format!("{guns} ({})", d + 1), 6, 8));
    }
    out.push((Arm::Cavalry, format!("2{horse}"), 4, 100));
    out
}

/// Spots for a corps deploying across `dir` around `centre`, by division:
/// two divisions side by side, each in two lines of four (guns among them),
/// the rest in reserve behind; horse on the flanks.
fn deployment(sim: &Sim, side: Side, order: &[(crate::Arm, String, u32, u32)], centre: V2, dir: V2) -> Vec<V2> {
    let raw = raw_deployment(sim, side, order, centre, dir);
    raw.into_iter().map(|p| on_land(sim, p, centre)).collect()
}

fn raw_deployment(sim: &Sim, side: Side, order: &[(crate::Arm, String, u32, u32)], centre: V2, dir: V2) -> Vec<V2> {
    use crate::Arm;
    let right = V2::local_to_world(dir, ONE, ZERO);
    let frontage = crate::SlotParams::new(sim.rules(side), 6, 100).line_frontage() + fxi(40);
    let foot: Vec<usize> = (0..order.len()).filter(|&i| order[i].0 != Arm::Cavalry).collect();
    // A division is its battalions and its battery, which ends it.
    let mut div_of = Vec::new();
    let mut d = 0i64;
    for &i in &foot {
        div_of.push(d);
        if order[i].0 == Arm::Artillery {
            d += 1;
        }
    }
    let div_width = frontage * fxi(4) + fxi(150);
    let mut spots = vec![centre; order.len()];
    let mut in_div = 0i64;
    for (k, &i) in foot.iter().enumerate() {
        if k > 0 && div_of[k] != div_of[k - 1] {
            in_div = 0;
        }
        let d = div_of[k];
        let (dcol, drow) = (d % 2, d / 2);
        let (line, slot) = (in_div / 4, in_div % 4);
        let across = div_width * (fxi(2 * dcol - 1) / fxi(2)) + frontage * (fxi(2 * slot - 3) / fxi(2));
        let back = fxi(700 * drow + 250 * line);
        spots[i] = centre + right.scale(across) - dir.scale(back);
        in_div += 1;
    }
    let mut flank = 0;
    for (i, u) in order.iter().enumerate() {
        if u.0 == Arm::Cavalry {
            let side = if flank % 2 == 0 { -ONE } else { ONE };
            spots[i] = centre + right.scale((div_width + fxi(250)) * side) - dir.scale(fxi(200));
            flank += 1;
        }
    }
    spots
}

/// How many of these spots stand on ground men can cross.
fn dry(sim: &Sim, spots: &[V2]) -> usize {
    spots.iter().filter(|&&p| sim.world.going_percent(p) >= 45).count()
}

/// A corps on the road. `column_m` is the road space it takes.
pub struct CorpsMarch {
    pub sim: Sim,
    pub column_m: Fx,
    pub road_m: Fx,
}

/// M5 exit scenario: a French corps of four divisions marches by the
/// island's longest road and deploys in two lines at the far end.
pub fn corps_march(world: Arc<World>, divisions: u32) -> CorpsMarch {
    let mut sim = Sim::new(world, ClockParams { start_s: 4 * 3600, day_of_year: 169, latitude_e2: 5068 }, march_armies());
    sim.lod = true;
    let (from, _, route) = longest_road(&sim).expect("a road between two towns");
    let order = corps_order(Side::French, divisions, 6);
    // Deploy across the road short of the far town, where the most of the
    // corps finds dry ground (the first such place on ties).
    let mut best = (0, ZERO);
    for k in 2..=12i64 {
        let back = fxi(500 * k);
        let (to, dir) = route.at(route.length() - back);
        let n = dry(&sim, &raw_deployment(&sim, Side::French, &order, to + dir.scale(fxi(200)), dir));
        if n > best.0 {
            best = (n, back);
        }
    }
    let back = best.1.max(fxi(1000));
    let (to, dir) = route.at(route.length() - back);
    let centre = on_land(&sim, to + dir.scale(fxi(200)), to);
    let spots = deployment(&sim, Side::French, &order, centre, dir);
    let mut column = ZERO;
    for (i, (arm, name, companies, per)) in order.iter().enumerate() {
        let id = sim.add_unit(Side::French, *arm, name, from, dir, Formation::Column, *companies, *per);
        column += crate::march::column_length(*arm, companies * per, *companies);
        sim.apply(Command::RoadMarch { bn: id, to, spot: spots[i], facing: dir }).expect("road march");
    }
    CorpsMarch { sim, column_m: column, road_m: route.length() - back }
}

fn march_armies() -> [Army; 2] {
    let french = Loadout::new(&["drill_quickstep", "drill_square"], SKELETON_BUDGET).expect("French loadout");
    let allied = Loadout::new(&["drill_quickstep", "drill_two_rank"], SKELETON_BUDGET).expect("Allied loadout");
    [
        Army { name: "French Corps".into(), rules: french.rules(), loadout: french },
        Army { name: "Allied Corps".into(), rules: allied.rules(), loadout: allied },
    ]
}

/// Hours (since the start) at which the head of the column reached the end
/// of its road, and at which the last unit stood formed at its spot.
pub fn run_corps_march(cm: &mut CorpsMarch, max_h: i64) -> (Option<f64>, Option<f64>) {
    let hours = |t: u64| t as f64 / (crate::TICKS_PER_SEC as f64 * 3600.0);
    let mut head = None;
    for _ in 0..max_h * 3600 * crate::TICKS_PER_SEC {
        cm.sim.step();
        if head.is_none() && cm.sim.road_left(0).is_some_and(|l| l == ZERO) {
            head = Some(hours(cm.sim.tick));
        }
        if cm.sim.tick.is_multiple_of(240) && (0..cm.sim.bns.len()).all(|i| cm.sim.deployed(i)) {
            return (head, Some(hours(cm.sim.tick)));
        }
    }
    (head, None)
}

/// A meeting engagement: two corps leave towns at either end of the longest
/// road and march toward each other. Nothing is "entered": the battle starts
/// when the advance guards come within 3 km and their men are resolved; the
/// rest of each corps arrives along the road over the following hours. The
/// French general attacks whatever has deployed; the Allied colonel holds.
pub fn meeting(world: Arc<World>, divisions: u32) -> Sim {
    let mut sim = Sim::new(world, ClockParams { start_s: 5 * 3600, day_of_year: 169, latitude_e2: 5068 }, march_armies());
    sim.lod = true;
    let (a, b, route) = longest_direct_road(&sim).expect("a road between two towns");
    let half = route.length() / fxi(2);
    let (fr_end, fr_dir) = route.at(half - fxi(500));
    let (al_end, al_dir) = route.at(half + fxi(500));
    let al_dir = -al_dir;
    let mut ids = [Vec::new(), Vec::new()];
    for (side, from, end, dir, divs) in [
        (Side::French, a, fr_end, fr_dir, divisions),
        (Side::Allied, b, al_end, al_dir, divisions.saturating_sub(1).max(1)),
    ] {
        let order = corps_order(side, divs, 4);
        let spots = deployment(&sim, side, &order, end, dir);
        for (i, (arm, name, companies, per)) in order.iter().enumerate() {
            let id = sim.add_unit(side, *arm, name, from, dir, Formation::Column, *companies, *per);
            sim.apply(Command::RoadMarch { bn: id, to: end, spot: spots[i], facing: dir }).expect("road march");
            if *arm == crate::Arm::Infantry {
                ids[side.idx()].push(id);
            }
        }
    }
    let general = sim.add_officer(Side::French, "Gen. Morand", a, ids[0].clone(), fx(45, 100), fx(3, 10), 30);
    let colonel = sim.add_officer(Side::Allied, "Col. Hale", b, ids[1].clone(), fx(3, 10), fx(6, 10), 30);
    sim.apply(Command::SetIntent { officer: general, intent: crate::Intent::Attack { objective: al_end } }).expect("intent");
    sim.apply(Command::SetIntent { officer: colonel, intent: crate::Intent::Hold { at: al_end, facing: al_dir, dig: false } })
        .expect("intent");
    // M7: each side a nation of this world, dressed and officered by it.
    sim.dress(None);
    sim
}

/// The doctrines a path can afford out of `budget` points, in its order.
pub fn path_loadout(path: crate::campaign::Path, budget: u32) -> Loadout {
    let mut l = Loadout::new(&[], 0).expect("empty loadout");
    let mut spent = 0;
    for id in path.doctrines() {
        let cost = rl_rules::doctrine(id).expect("path doctrine").cost;
        if spent + cost <= budget && l.adopt(id).is_ok() {
            spent += cost;
        }
    }
    l
}

/// Doctrine budget for the duel armies.
pub const DUEL_BUDGET: u32 = 6;

/// M6 exit scenario: two small armies of equal cost, each built and drilled
/// along one doctrine path and led by a marshal of that school, meet on open
/// ground 1 km apart. Shock and fire paths attack (shock in column with the
/// bayonet, fire deploying to fight it out with musketry); the guns path
/// stands and lets its grand battery work.
pub fn doctrine_duel(world: Arc<World>, seed: u64, paths: [crate::campaign::Path; 2]) -> Sim {
    use crate::Arm;
    use crate::campaign::{Campaign, Marshal};
    let armies = [Side::French, Side::Allied].map(|s| {
        let l = path_loadout(paths[s.idx()], DUEL_BUDGET);
        Army { name: format!("{} ({})", ["French", "Allied"][s.idx()], paths[s.idx()].name()), rules: l.rules(), loadout: l }
    });
    let mut sim = Sim::new(world.clone(), ClockParams { start_s: 15 * 3600, day_of_year: 169, latitude_e2: 5068 }, armies)
        .with_seed(seed);
    let (site, dir) = open_ground(&world, 1000);
    let mut marshals = Vec::new();
    for side in Side::BOTH {
        let path = paths[side.idx()];
        let (centre, facing) = match side {
            Side::French => (site, dir),
            Side::Allied => (site + dir.scale(fxi(1000)), -dir),
        };
        let right = V2::local_to_world(facing, ONE, ZERO);
        let mix = path.mix();
        let frontage = crate::SlotParams::new(sim.rules(side), 6, 100).line_frontage() + fxi(30);
        let n_inf = mix[0] as i64;
        let mut foot = Vec::new();
        for k in 0..n_inf {
            let p = centre + right.scale(frontage * (fxi(2 * k - (n_inf - 1)) / fxi(2)));
            let name = format!("{} {}", ["Ligne", "Foot"][side.idx()], k + 1);
            let f = if path == crate::campaign::Path::Shock { Formation::Column } else { Formation::Line };
            foot.push(sim.add_unit(side, Arm::Infantry, &name, p, facing, f, 6, 100));
        }
        let wing = frontage * fxi(n_inf) / fxi(2) + fxi(60);
        for k in 0..mix[2] as i64 {
            let s = if k % 2 == 0 { ONE } else { -ONE };
            let p = centre + right.scale((wing + fxi(60 * (k / 2))) * s) + facing.scale(fxi(20));
            sim.add_unit(side, Arm::Artillery, &format!("Battery {}", k + 1), p, facing, Formation::Line, 6, 8);
        }
        for k in 0..mix[1] as i64 {
            let s = if k % 2 == 0 { -ONE } else { ONE };
            let p = centre + right.scale((wing + fxi(150)) * s) - facing.scale(fxi(200));
            sim.add_unit(side, Arm::Cavalry, &format!("Horse {}", k + 1), p, facing, Formation::Line, 2, 100);
        }
        let (aggression, caution) = path.temper();
        let officer = sim.add_officer(side, ["Gen. Morand", "Gen. Hale"][side.idx()], centre - facing.scale(fxi(80)), foot, aggression, caution, 20);
        // The duels measure the doctrine paths, so they keep the M6
        // marshal, whose battle plan is its path's (and the S2 numbers).
        let mut mar = Marshal::new(side, path, officer);
        mar.brain = crate::marshal::Brain::Classic;
        marshals.push(mar);
    }
    sim.campaign = Some(Campaign { marshals, think_ticks: 60 * crate::TICKS_PER_SEC as u64, ..Campaign::default() });
    sim
}

/// An army is beaten when half its foot is running at once (or gone).
pub fn army_broken(sim: &Sim, side: Side) -> bool {
    let foot: Vec<&crate::Battalion> = sim.bns.iter().filter(|b| b.side == side && b.kind == crate::Arm::Infantry).collect();
    let out = foot.iter().filter(|b| b.morale == crate::Morale::Routing || b.alive * 4 < b.men).count();
    !foot.is_empty() && out * 2 >= foot.len()
}

/// Fighting strength left, per mille of the men a side started with:
/// running men count a third.
pub fn strength(sim: &Sim, side: Side) -> u32 {
    let (mut now, mut start) = (0u64, 0u64);
    for b in sim.bns.iter().filter(|b| b.side == side) {
        start += b.men as u64;
        now += if b.morale == crate::Morale::Routing { b.alive as u64 / 3 } else { b.alive as u64 };
    }
    (now * 1000 / start.max(1)) as u32
}

/// Fight a duel to a decision, the way period battles ended (S2): an army
/// breaks, its will is spent, or at dusk the side with less will leaves the
/// field. `max_s` is only a safety cap; a duel still undecided then (or one
/// whose battle lapsed with no one firing) is a draw.
pub fn duel_verdict(sim: &mut Sim, max_s: i64) -> Option<Side> {
    let seen = sim.will.history.len();
    for _ in 0..max_s * crate::TICKS_PER_SEC {
        sim.step();
        if sim.will.history.len() > seen {
            return sim.will.history[seen].winner();
        }
    }
    None
}

/// One duel's result: winner and the tally.
pub fn run_duel(world: Arc<World>, seed: u64, paths: [crate::campaign::Path; 2], max_s: i64) -> (Option<Side>, crate::Tally) {
    let mut sim = doctrine_duel(world, seed, paths);
    let w = duel_verdict(&mut sim, max_s);
    (w, sim.tally)
}

/// Results of one doctrine path over many duels.
#[derive(Clone, Debug, Default)]
pub struct PathStats {
    pub games: u32,
    pub won: u32,
    pub lost: u32,
    /// Enemy men struck by its muskets and by its guns.
    pub musket: u32,
    pub guns: u32,
    /// Enemy battalions it broke by shock, and by fire and threat.
    pub routs_shock: u32,
    pub routs_fire: u32,
    /// M11: enemy men its skirmishers struck beyond musket range, and enemy
    /// battalions its horse broke.
    pub screen_hits: u32,
    pub routs_horse: u32,
    /// Wins against each other path.
    pub beat: [u32; 5],
    pub met: [u32; 5],
}

impl PathStats {
    pub fn musket_share(&self) -> f64 {
        self.musket as f64 / (self.musket + self.guns).max(1) as f64
    }
    pub fn gun_share(&self) -> f64 {
        self.guns as f64 / (self.musket + self.guns).max(1) as f64
    }
    pub fn shock_share(&self) -> f64 {
        self.routs_shock as f64 / (self.routs_shock + self.routs_fire).max(1) as f64
    }
    /// M11: share of its men's hits made by skirmishers out beyond musket range.
    pub fn screen_share(&self) -> f64 {
        self.screen_hits as f64 / self.musket.max(1) as f64
    }
    /// M11: enemy battalions its horse broke, per duel.
    pub fn horse_per_game(&self) -> f64 {
        self.routs_horse as f64 / self.games.max(1) as f64
    }
    /// Share of decided duels won.
    pub fn win_share(&self) -> f64 {
        self.won as f64 / (self.won + self.lost).max(1) as f64
    }
}

/// Every path against every other, `seeds` duels a pairing, sides
/// alternating with the seed. Runs on all cores; the result does not depend
/// on how the work is split.
/// Indexed by `Path as usize`; the M6 three only.
pub fn path_round_robin(world: Arc<World>, seeds: u64, max_s: i64) -> [PathStats; 5] {
    path_round_robin_of(world, &crate::campaign::Path::CLASSIC, seeds, max_s)
}

/// M11: every path of `paths` against every other.
pub fn path_round_robin_of(world: Arc<World>, paths: &[crate::campaign::Path], seeds: u64, max_s: i64) -> [PathStats; 5] {
    use crate::campaign::Path;
    let pairs: Vec<(Path, Path)> =
        paths.iter().enumerate().flat_map(|(i, &a)| paths[i + 1..].iter().map(move |&b| (a, b))).collect();
    let jobs: Vec<(Path, Path, u64)> = pairs.iter().flat_map(|&(a, b)| (0..seeds).map(move |s| (a, b, s))).collect();
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(jobs.len().max(1));
    let results: Vec<(Path, Path, u64, Option<Side>, crate::Tally)> = std::thread::scope(|sc| {
        let handles: Vec<_> = (0..threads)
            .map(|t| {
                let jobs = &jobs;
                let world = world.clone();
                sc.spawn(move || {
                    jobs.iter()
                        .skip(t)
                        .step_by(threads)
                        .map(|&(a, b, seed)| {
                            // Odd seeds put path `a` on the Allied side.
                            let paths = if seed % 2 == 0 { [a, b] } else { [b, a] };
                            let (w, tally) = run_duel(world.clone(), 1000 + seed, paths, max_s);
                            (paths[0], paths[1], seed, w, tally)
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        handles.into_iter().flat_map(|h| h.join().expect("duel thread")).collect()
    });
    let mut stats: [PathStats; 5] = Default::default();
    for (fr, al, _, w, t) in results {
        for (side, path, foe) in [(Side::French, fr, al), (Side::Allied, al, fr)] {
            let s = &mut stats[path as usize];
            let i = side.idx();
            s.games += 1;
            s.met[foe as usize] += 1;
            if w == Some(side) {
                s.won += 1;
                s.beat[foe as usize] += 1;
            } else if w.is_some() {
                s.lost += 1;
            }
            s.musket += t.kills[i][crate::Arm::Infantry as usize];
            s.guns += t.kills[i][crate::Arm::Artillery as usize];
            s.routs_shock += t.routs_shock[i];
            s.routs_fire += t.routs_fire[i];
            s.screen_hits += t.screen_hits[i];
            s.routs_horse += t.routs_horse[i];
        }
    }
    stats
}

/// (path a, path b, a's wins, b's wins, games) for each pairing.
pub fn pairings(stats: &[PathStats; 5]) -> Vec<(&'static str, &'static str, u32, u32, u32)> {
    use crate::campaign::Path;
    let mut out = Vec::new();
    for a in Path::ALL {
        for b in Path::ALL {
            if (a as usize) < (b as usize) && stats[a as usize].met[b as usize] > 0 {
                let (sa, sb) = (&stats[a as usize], &stats[b as usize]);
                out.push((a.name(), b.name(), sa.beat[b as usize], sb.beat[a as usize], sa.met[b as usize]));
            }
        }
    }
    out
}

/// M6: a campaign. Each side starts at one end of the island's longest
/// road with a corps of `divisions` divisions, a home town with a depot and
/// barracks, and the towns nearest it. A marshal of the given doctrine path
/// runs each side: adopting doctrine as points come in, building, raising
/// regiments and marching on towns; it fights when the armies meet.
/// Capture drill: the smallest test of taking ground. A French battalion
/// and a squadron stand a kilometre from an unheld village; an Allied
/// light battalion waits beyond it, near enough to contest the place if it
/// is sent in. Nobody is run by a marshal: both sides are for the player
/// (or a test) to order. Towns, provinces, sieges, raids and the purse
/// work as on campaign; the battle systems run every tick (no quiet minutes).
///
/// Returns the sim; the village is `capture_drill_target(&sim)`.
pub fn capture_drill(world: Arc<World>) -> Sim {
    use crate::Arm;
    use crate::campaign::{Campaign, HOUR, Purse, Town};
    let empty = Loadout::new(&[], 0).expect("empty loadout");
    let armies = [Side::French, Side::Allied].map(|s| Army {
        name: ["French Detachment", "Allied Detachment"][s.idx()].into(),
        rules: empty.rules(),
        loadout: empty.clone(),
    });
    let mut sim = Sim::new(world.clone(), ClockParams { start_s: 8 * 3600, day_of_year: 160, latitude_e2: 5068 }, armies);
    let st = &world.settlements;
    let towns: Vec<Town> = st
        .iter()
        .map(|t| {
            let mut town = Town::new(t.name.clone(), t.pos, t.rank);
            town.fortified = t.fortified;
            town.garrison = town.max_garrison();
            town
        })
        .collect();
    let target = drill_village(&sim);
    let tp = st[target].pos;
    // Approach from whichever side is land; the enemy waits on the other.
    let dir = [V2::from_int(1, 0), V2::from_int(-1, 0), V2::from_int(0, 1), V2::from_int(0, -1)]
        .into_iter()
        .find(|&d| sim.world.going_percent(tp - d.scale(fxi(1_000))) >= 45)
        .unwrap_or(V2::from_int(0, 1));
    let right = V2::local_to_world(dir, ONE, ZERO);
    let start = on_land(&sim, tp - dir.scale(fxi(1_000)), tp);
    sim.add_unit(Side::French, Arm::Infantry, "1er Bataillon, 9e Léger", start, dir, Formation::Column, 6, 100);
    let horse = on_land(&sim, start + right.scale(fxi(150)), start);
    sim.add_unit(Side::French, Arm::Cavalry, "2e Escadron, 5e Hussards", horse, dir, Formation::Column, 2, 60);
    let wait = on_land(&sim, tp + dir.scale(fxi(1_400)), tp);
    sim.add_unit(Side::Allied, Arm::Infantry, "Light Bn, KGL", wait, -dir, Formation::Line, 6, 60);
    let provinces = crate::territory::provinces(&world, &towns);
    let purse = Purse { recruits: 0, money: 0, points: 0, merit: 0 };
    sim.campaign = Some(Campaign { towns, purse: [purse; 2], think_ticks: HOUR, provinces, ..Campaign::default() });
    sim
}

/// The village the capture drill is about (an index into the campaign's towns).
pub fn capture_drill_target(sim: &Sim) -> u32 {
    drill_village(sim) as u32
}

/// An open, unwalled village with land on at least two sides: the first one
/// in the world's order (deterministic from the seed).
fn drill_village(sim: &Sim) -> usize {
    let st = &sim.world.settlements;
    (0..st.len())
        .filter(|&i| st[i].rank == 1 && !st[i].fortified)
        .find(|&i| {
            [(1_000, 0), (-1_000, 0), (0, 1_000), (0, -1_000)]
                .iter()
                .filter(|&&(dx, dy)| sim.world.going_percent(st[i].pos + V2::from_int(dx, dy)) >= 45)
                .count()
                >= 2
        })
        .or_else(|| (0..st.len()).find(|&i| st[i].rank == 1))
        .expect("a village")
}

pub fn campaign(world: Arc<World>, paths: [crate::campaign::Path; 2], divisions: u32) -> Sim {
    campaign_corps(world, paths, divisions, 1)
}

/// M9: a campaign with `corps` corps a side, each of `divisions` divisions,
/// its own commander (a marshal of its own) and its own baggage train.
pub fn campaign_corps(
    world: Arc<World>,
    paths: [crate::campaign::Path; 2],
    divisions: u32,
    corps: u32,
) -> Sim {
    let corps = corps.clamp(1, 6);
    use crate::campaign::{Building, Campaign, HOUR, MARSHAL_H, Marshal, Purse, Town};
    let empty = Loadout::new(&[], 0).expect("empty loadout");
    let armies = [Side::French, Side::Allied].map(|s| Army {
        name: format!("{} ({})", ["Army of the North", "Allied Army"][s.idx()], paths[s.idx()].name()),
        rules: empty.rules(),
        loadout: empty.clone(),
    });
    let mut sim = Sim::new(world.clone(), ClockParams { start_s: 6 * 3600, day_of_year: 160, latitude_e2: 5068 }, armies);
    sim.lod = true;
    // terrain: weeks of campaigning see rain, fog and mud.
    sim.enable_weather(None);
    // Home towns: the settlements at either end of the longest fairly direct
    // road. history: a winding coast road can join two neighbours by a long
    // way round; the armies need room between their homes.
    let st = &world.settlements;
    let mut best: Option<(Fx, usize, usize)> = None;
    for i in 0..st.len() {
        for j in i + 1..st.len() {
            if let Some(r) = sim.roads.route(st[i].pos, st[j].pos)
                && r.length().to_num::<i64>() * 100 <= st[i].pos.dist(st[j].pos).to_num::<i64>() * 150
                && best.is_none_or(|b| r.length() > b.0)
            {
                best = Some((r.length(), i, j));
            }
        }
    }
    let (_, hf, ha) = best.expect("two towns joined by road");
    let span = st[hf].pos.dist(st[ha].pos);
    let mut towns: Vec<Town> = st
        .iter()
        .map(|t| {
            let mut town = Town::new(t.name.clone(), t.pos, t.rank);
            // terrain: the capital's wall and citadel.
            town.fortified = t.fortified;
            town.garrison = town.max_garrison();
            town
        })
        .collect();
    for (k, t) in towns.iter_mut().enumerate() {
        if k == hf || t.pos.dist(st[hf].pos) < span * fx(3, 10) {
            t.owner = Some(Side::French);
        } else if k == ha || t.pos.dist(st[ha].pos) < span * fx(3, 10) {
            t.owner = Some(Side::Allied);
        }
    }
    for h in [hf, ha] {
        // Home towns rank as towns, whatever their size, and are garrisoned as such.
        towns[h].rank = 0;
        towns[h].garrison = towns[h].max_garrison();
        towns[h].built[Building::Depot as usize] = true;
        towns[h].built[Building::Barracks as usize] = true;
    }
    let mut marshals = Vec::new();
    for (side, home, other) in [(Side::French, hf, ha), (Side::Allied, ha, hf)] {
        let (hp, op) = (st[home].pos, st[other].pos);
        let dir = (op - hp).norm();
        let right = V2::local_to_world(dir, ONE, ZERO);
        for k in 0..corps {
            // Corps side by side, 2.5 km apart, across the line of advance.
            let off = fxi(2_500) * (fxi(2 * k as i64 - (corps as i64 - 1)) / fxi(2));
            let centre = on_land(&sim, hp + dir.scale(fxi(400)) + right.scale(off), hp);
            let order = corps_order(side, divisions, 4);
            let spots = deployment(&sim, side, &order, centre, dir);
            let mut foot = Vec::new();
            for (i, (arm, name, companies, per)) in order.iter().enumerate() {
                let name = if corps > 1 {
                    format!("{name} ({})", CORPS[k as usize])
                } else {
                    name.clone()
                };
                let id = sim.add_unit(
                    side,
                    *arm,
                    &name,
                    spots[i],
                    dir,
                    Formation::Column,
                    *companies,
                    *per,
                );
                sim.bns[id as usize].corps = k as u8;
                if *arm == crate::Arm::Infantry {
                    foot.push(id);
                }
            }
            let path = paths[side.idx()];
            let (aggression, caution) = path.temper();
            let general = [
                [
                    "Gen. Morand",
                    "Gen. Lasalle",
                    "Gen. Friant",
                    "Gen. Gudin",
                    "Gen. Ney",
                    "Gen. Soult",
                ],
                [
                    "Gen. Hale",
                    "Gen. Picton",
                    "Gen. Hill",
                    "Gen. Graham",
                    "Gen. Cole",
                    "Gen. Clinton",
                ],
            ][side.idx()][k as usize];
            let officer = sim.add_officer(side, general, centre, foot, aggression, caution, 30);
            marshals.push(Marshal { corps: k as u8, ..Marshal::new(side, path, officer) });
        }
    }
    let purse = Purse { recruits: 600, money: 600, points: 2, merit: 0 };
    let homes = [Some(hf as u32), Some(ha as u32)];
    let provinces = crate::territory::provinces(&world, &towns);
    sim.campaign = Some(Campaign { towns, purse: [purse; 2], marshals, think_ticks: MARSHAL_H * HOUR, homes, provinces, ..Campaign::default() });
    // M8: the marshals' orders ride as dispatches, each in two copies.
    sim.enable_dispatches(2);
    // M9: each corps has its baggage train, and the men their bread and shoes.
    let officers: Vec<u32> = sim.campaign.as_ref().map(|c| c.marshals.iter().map(|m| m.officer).collect()).unwrap_or_default();
    sim.enable_logistics(&officers);
    // history: the trains start loading at the home depot, on the corps'
    // side of it (corps stand 2.5 km apart, so the outer ones are well off it).
    let starts: Vec<V2> = sim
        .logistics
        .trains
        .iter()
        .map(|t| {
            let home = st[if t.side == Side::French { hf } else { ha }].pos;
            let off = t.pos - home;
            if off.len() > fxi(800) { on_land(&sim, home + off.norm().scale(fxi(800)), home) } else { t.pos }
        })
        .collect();
    for (t, p) in sim.logistics.trains.iter_mut().zip(starts) {
        t.pos = p;
    }
    // M7: each side a nation of this world, dressed and officered by it.
    sim.dress(None);
    // M14: governments, war aims and the patrons of the towns.
    sim.enable_politics();
    sim
}

/// Corps numbers, for names.
const CORPS: [&str; 6] = ["I", "II", "III", "IV", "V", "VI"];

/// Build a scenario by name, as a save names it.
pub fn by_name(world: Arc<World>, name: &str, args: &[String]) -> Option<Sim> {
    // terrain: `weather=<sky>` (clear, rain, storm, snow, fog...) holds that
    // sky; `weather=changing` lets it change. Kept in the save's arguments.
    let sky = args.iter().find_map(|a| a.strip_prefix("weather="));
    // history: `world=<settings>` is how the island was generated; the
    // world passed in was built from it (`GenSettings::from_args`).
    let args: Vec<String> = args.iter().filter(|a| !a.starts_with("weather=") && !a.starts_with("world=")).cloned().collect();
    let mut sim = by_name_inner(world, name, &args)?;
    match sky {
        Some("changing") => sim.enable_weather(None),
        Some(k) => sim.enable_weather(Some(crate::weather::Sky::parse(k)?)),
        None => {}
    }
    Some(sim)
}

fn by_name_inner(world: Arc<World>, name: &str, args: &[String]) -> Option<Sim> {
    use crate::campaign::Path;
    match name {
        // The sandbox's capture stage: march in, invest, take the village.
        "capture" => Some(capture_drill(world)),
        "campaign" => {
            let fr = Path::parse(args.first()?)?;
            let al = Path::parse(args.get(1)?)?;
            let divisions = args.get(2).and_then(|d| d.parse().ok()).unwrap_or(2);
            // M9: `corps=N` anywhere after the paths: N corps a side.
            let corps = args
                .iter()
                .find_map(|a| a.strip_prefix("corps="))
                .and_then(|n| n.parse().ok())
                .unwrap_or(1);
            let mut sim = campaign_corps(world, [fr, al], divisions, corps);
            // "play": the French are the player's, not a marshal's.
            if args.iter().skip(3).any(|a| a == "play")
                && let Some(c) = sim.campaign.as_mut()
            {
                c.marshals.retain(|m| m.side != Side::French);
                // M14: the director writes to the player's side.
                if let Some(p) = c.politics.as_mut() {
                    p.writes_to[Side::French.idx()] = true;
                }
            }
            Some(sim)
        }
        "battle" => Some(battle(world, args.first().is_some_and(|a| a == "auto"))),
        // The training ground: one drill, named in the first argument.
        "training" => crate::training::drill(world, crate::training::Drill::parse(args.first()?)?),
        "meeting" => Some(meeting(world, args.first().and_then(|d| d.parse().ok()).unwrap_or(2))),
        // M7: an order of battle, carried whole in the first argument.
        "oob" => {
            let oob = crate::oob::Oob::from_arg(args.first()?)?;
            let seed = world.params.seed;
            Some(crate::oob::battle(world, &oob, seed))
        }
        _ => None,
    }
}

/// Load a save: rebuild its scenario and replay its commands.
pub fn load(world: Arc<World>, save: &crate::save::Save) -> Option<Sim> {
    let start = by_name(world, &save.scenario, &save.args)?;
    Some(Sim::replay(start, &save.log, save.tick))
}
