//! Headless Ridgeline: world previews, runs, determinism checks, benchmarks.

use rl_sim::{Formation, Side, Sim, scenario};
use rl_world::{Ground, World, WorldParams};
use std::sync::Arc;
use std::time::Instant;

fn arg(args: &[String], name: &str, default: i64) -> i64 {
    args.windows(2).find(|w| w[0] == name).and_then(|w| w[1].parse().ok()).unwrap_or(default)
}

fn params(args: &[String]) -> WorldParams {
    WorldParams { seed: arg(args, "--seed", 1809) as u64, size_m: arg(args, "--size", 12_288), spacing_m: 16 }
}

/// `--world <preset or key=value,...>`: the island's generation settings.
fn settings(args: &[String]) -> rl_world::GenSettings {
    match args.windows(2).find(|w| w[0] == "--world") {
        Some(w) => rl_world::GenSettings::preset_or_parse(&w[1]).unwrap_or_else(|| {
            let presets: Vec<&str> = rl_world::PRESETS.iter().map(|p| p.0).collect();
            panic!("--world: a preset ({}) or key=value pairs (land, relief, rain, temp, forest, towns, years, peoples, strife, roads)", presets.join(", "))
        }),
        None => rl_world::GenSettings::default(),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("world") => world(&args),
        Some("run") => run(&args),
        Some("determinism") => determinism(&args),
        Some("bench") => bench(&args),
        Some("duel") => duel(&args),
        Some("arms") => arms(&args),
        Some("assault") => assault(&args),
        Some("march") => march(&args),
        Some("meeting") => meeting(&args),
        Some("paths") => paths(&args),
        Some("campaign") => campaign(&args),
        Some("oob") => oob(&args),
        Some("replay") => replay(&args),
        Some("trial") => trial(&args),
        _ => {
            eprintln!(
                "usage: ridgeline <command> [--seed N] [--size M]\n\
                 \x20 world [--out map.ppm] [--px M]  generate the island, list it, write a preview (M metres a pixel)\n\
                 \x20 run [--ticks N]         run the skeleton scenario headless and print the state hash\n\
                 \x20 determinism             twin runs and a log replay must hash equal\n\
                 \x20 march [--divisions N]  M5: a corps marches by road and deploys; prints the hours\n\
                 \x20 meeting [--hours H]    M5: two corps meet on the road; prints how the battle grows\n\
                 \x20 paths [--seeds N] [--minutes M]  M6/S2: doctrine paths fight to a decision or dusk; who wins, and how\n\
                 \x20 campaign [--french P] [--allied P] [--days D] [--divisions N] [--corps N] [--save F] [--load F]  M6/M9: a campaign (P: fire, shock, guns)\n\
                 \x20 oob new [--out F] | check F | fight F [--save S]  M7: write, check or fight an order of battle\n\
                 \x20 replay F [--every MIN]  M7: play a save back, with keyframes; checks the hash at the end\n\
                 \x20 trial [--a grand] [--b passive] [--seeds N] [--days D]  campaigns between AIs (grand, classic, passive); who takes the other's capital\n\
                 \x20 bench [--men N]         ticks per second (with --men: the battle, reserves up to N men)"
            );
            std::process::exit(2);
        }
    }
}

fn world(args: &[String]) {
    let t = Instant::now();
    let w = World::generate_with(params(args), settings(args));
    let land = w.height_cm.iter().filter(|&&h| h > 0).count();
    println!(
        "{} x {} samples, {:.0}% land ({} km²), highest {:.0} m, {} settlements, {} roads, {} tracks ({} ms)",
        w.n,
        w.n,
        100.0 * land as f64 / (w.n * w.n) as f64,
        w.land_km2(),
        *w.height_cm.iter().max().unwrap() as f64 / 100.0,
        w.settlements.len(),
        w.roads.len(),
        w.tracks.len(),
        t.elapsed().as_millis()
    );
    let widest = w.rivers.iter().flat_map(|r| r.pts.iter().map(|p| p.w)).max().unwrap_or(0);
    println!(
        "  {} rivers (widest {} m), {} lakes, {} bridges, {} fords, {} forts, {} buildings, {} farms, {} herds",
        w.rivers.len(),
        widest,
        w.lakes.len(),
        w.bridges.len(),
        w.fords.len(),
        w.forts.len(),
        w.buildings.len(),
        w.farms.len(),
        w.herds.len()
    );
    let mut cover: Vec<(usize, Ground)> = Ground::ALL.iter().map(|&g| (w.ground.iter().filter(|&&x| x == g).count(), g)).collect();
    cover.sort_by_key(|c| std::cmp::Reverse(c.0));
    let land_cells = w.ground.iter().filter(|g| **g != Ground::Sea).count().max(1);
    let line: Vec<String> = cover.iter().filter(|c| c.1 != Ground::Sea && c.0 > 0).map(|(c, g)| format!("{} {:.1}%", g.name(), 100.0 * *c as f64 / land_cells as f64)).collect();
    println!("  land cover: {}", line.join(", "));
    let mut biomes: Vec<(usize, rl_world::Biome)> = rl_world::Biome::ALL.iter().map(|&b| (w.biome.iter().zip(&w.height_cm).filter(|&(&x, &h)| x == b as u8 && h > 0).count(), b)).collect();
    biomes.sort_by_key(|c| std::cmp::Reverse(c.0));
    let land_n = land.max(1);
    let line: Vec<String> = biomes.iter().filter(|c| c.0 > 0).map(|(c, b)| format!("{} {:.0}%", b.name(), 100.0 * *c as f64 / land_n as f64)).collect();
    println!("  climate: {} (mean {:.1} °C, {} mm); biomes: {}", w.climate.describe(), w.climate.mean_temp_c10 as f32 / 10.0, w.climate.mean_rain_mm, line.join(", "));
    let mut rocks: Vec<(usize, rl_world::Rock)> = rl_world::Rock::ALL.iter().map(|&r| (w.rock.iter().zip(&w.height_cm).filter(|&(&x, &h)| x == r as u8 && h > 0).count(), r)).collect();
    rocks.sort_by_key(|c| std::cmp::Reverse(c.0));
    let line: Vec<String> = rocks.iter().filter(|c| c.0 > 0).map(|(c, r)| format!("{} {:.0}%", r.name(), 100.0 * *c as f64 / land_n as f64)).collect();
    let deps: Vec<String> = w.deposits.iter().map(|d| d.kind.name().to_string()).collect();
    println!("  rock: {}; deposits: {}", line.join(", "), deps.join(", "));
    let h = &w.history;
    println!("  {}", h.summary());
    for p in &h.peoples {
        let fate = match p.absorbed_by {
            Some(b) => format!("absorbed by the {}", h.peoples[b as usize].folk),
            None => "endure".to_string(),
        };
        println!("    the {:<16} came {:>5}, keep {}, {}", p.folk, p.arrived, p.faith, fate);
    }
    println!(
        "  {} harbours, {} sea lanes; {} events, {} figures, {} sites ({} ruined)",
        w.harbours.len(),
        w.sea_lanes.len(),
        h.events.len(),
        h.figures.len(),
        h.sites.len(),
        h.sites.iter().filter(|s| s.state == rl_world::history::SiteState::Ruined).count()
    );
    for (i, s) in w.settlements.iter().enumerate() {
        let (x, y) = s.pos.to_f32();
        let kind = if s.city { "city" } else { ["town", "village", "hamlet"][s.rank as usize] };
        let houses = w.buildings.iter().filter(|b| b.settlement == i as u16).count();
        let tags = [(s.port, " port"), (s.river, " river"), (s.fortified, " fortified"), (s.walled, " walled"), (s.mine.is_some(), " mine")].iter().filter(|t| t.0).map(|t| t.1).collect::<String>();
        let folk = &h.peoples[s.people as usize].folk;
        println!("  {:<16} {:>5} m E {:>5} m N  {:<7} {:>4} buildings, {:>5} souls, since {:>5}, {folk}{}", s.name, x as i32, y as i32, kind, houses, s.pop, s.founded, tags);
    }
    for kind in [rl_world::RegionKind::Political, rl_world::RegionKind::Physical, rl_world::RegionKind::Climate] {
        let rs: Vec<String> = w.regions.iter().filter(|r| r.kind == kind).map(|r| format!("{} ({} km²)", r.name, r.km2)).collect();
        println!("  {:?} regions: {}", kind, rs.join("; "));
    }
    let fs: Vec<String> = w.features.iter().map(|f| format!("{} [{}]", f.name, f.kind.name())).collect();
    println!("  features: {}", fs.join("; "));
    let ways: Vec<String> = rl_world::WayKind::ALL
        .iter()
        .map(|&k| {
            let km: f32 = w.ways_of(k).map(|x| x.length_m()).sum::<f32>() / 1000.0;
            format!("{} {:.0} km", k.name(), km)
        })
        .collect();
    let named: Vec<String> = w.ways.iter().filter_map(|x| x.name.clone()).collect();
    println!("  ways: {}; named: {}", ways.join(", "), named.join(", "));
    if let Some(s) = w.settlements.get(1) {
        println!("  {} lies {}", s.name, w.describe_place(s.pos.x.to_num::<i64>() + 900, s.pos.y.to_num()));
    }
    let lines = arg(args, "--chronicle", 0) as usize;
    if lines > 0 {
        println!("  The chronicle of {}:", h.island);
        for l in h.chronicle(lines) {
            println!("    {l}");
        }
    }
    let out = args.windows(2).find(|a| a[0] == "--out").map(|a| a[1].clone()).unwrap_or("map.ppm".into());
    // Metres per pixel (default: one pixel per sample).
    let px = arg(args, "--px", w.params.spacing_m).max(1);
    let side = (w.size_m() / px) as usize;
    let mut rgb = vec![0u8; side * side * 3];
    for row in 0..side {
        for col in 0..side {
            let (x, y) = (col as i64 * px, (side - 1 - row) as i64 * px);
            let g = w.ground_at_m(x, y);
            let h = w.height_cm_at(x * 100, y * 100);
            let s = ((h.max(0) as f32 / 60_000.0).min(1.0) * 90.0) as i32;
            let c: [i32; 3] = match g {
                Ground::Sea => [32, 62, 118],
                Ground::River => [52, 104, 190],
                Ground::Lake => [48, 92, 170],
                Ground::Beach => [220, 208, 160],
                Ground::Grass => [96 + s, 146 + s / 2, 66],
                Ground::Field => [196, 178, 100],
                Ground::Pasture => [128, 168, 82],
                Ground::Orchard => [88, 138, 58],
                Ground::Forest => [34 + s / 3, 88 + s / 3, 44],
                Ground::Swamp => [62, 92, 72],
                Ground::Marsh => [110, 128, 104],
                Ground::Heath => [150, 128, 104],
                Ground::Alpine => [176, 178, 162],
                Ground::Rock => [104 + s / 2, 98 + s / 2, 92 + s / 2],
                Ground::Road => [124, 84, 44],
                Ground::Town => [178, 160, 140],
                Ground::Bridge => [70, 50, 40],
                Ground::Ford => [120, 160, 200],
                Ground::Fort => [90, 80, 70],
            };
            // Hillshade from the north-west.
            let hx = w.height_cm_at((x + px) * 100, y * 100) - w.height_cm_at((x - px) * 100, y * 100);
            let hy = w.height_cm_at(x * 100, (y + px) * 100) - w.height_cm_at(x * 100, (y - px) * 100);
            let shade = if g.is_water() { 0 } else { ((hy - hx) * 40 / (px * 100 * 2)).clamp(-60, 60) as i32 };
            let k = (row * side + col) * 3;
            for c3 in 0..3 {
                rgb[k + c3] = (c[c3] + shade).clamp(0, 255) as u8;
            }
        }
    }
    let mut put = |x: i64, y: i64, c: [u8; 3]| {
        let (col, row) = (x / px, side as i64 - 1 - y / px);
        if col >= 0 && row >= 0 && (col as usize) < side && (row as usize) < side {
            let k = (row as usize * side + col as usize) * 3;
            rgb[k..k + 3].copy_from_slice(&c);
        }
    };
    for b in &w.buildings {
        let (x, y) = (b.x_dm as i64 / 10, b.y_dm as i64 / 10);
        let c = match b.kind {
            rl_world::BuildingKind::Church | rl_world::BuildingKind::Cathedral => [240, 240, 240],
            rl_world::BuildingKind::Ruin => [120, 116, 110],
            rl_world::BuildingKind::Keep | rl_world::BuildingKind::Lighthouse => [20, 20, 20],
            rl_world::BuildingKind::MineHead => [60, 40, 90],
            _ => [150, 48, 40],
        };
        let r = ((b.half_l_dm.max(b.half_w_dm) as i64 / 10) / px).max(0);
        for dy in -r..=r {
            for dx in -r..=r {
                put(x + dx * px, y + dy * px, c);
            }
        }
    }
    for b in &w.bridges {
        put(b.x as i64, b.y as i64, [20, 20, 20]);
    }
    for h in &w.herds {
        put(h.x as i64, h.y as i64, [250, 250, 235]);
    }
    // Sea lanes, dotted.
    for lane in &w.sea_lanes {
        for seg in lane.windows(2) {
            let (a, b) = (seg[0].to_f32(), seg[1].to_f32());
            let n = ((b.0 - a.0).hypot(b.1 - a.1) / px as f32) as i64;
            for k in (0..n.max(1)).step_by(3) {
                let t = k as f32 / n.max(1) as f32;
                put((a.0 + (b.0 - a.0) * t) as i64, (a.1 + (b.1 - a.1) * t) as i64, [210, 225, 240]);
            }
        }
    }
    for hb in &w.harbours {
        for k in 0..6 {
            put(hb.x as i64 + k * px, hb.y as i64, [255, 240, 120]);
        }
    }
    let mut img = format!("P6 {side} {side} 255\n").into_bytes();
    img.extend_from_slice(&rgb);
    std::fs::write(&out, img).expect("write preview");
    println!("wrote {out}");
}

fn run(args: &[String]) {
    let ticks = arg(args, "--ticks", 2_400) as u64;
    let mut sim = scenario::skeleton_world(params(args));
    for _ in 0..ticks {
        sim.step();
    }
    let s = sim.time_of_day_s();
    println!("{} ticks, clock {:02}:{:02}, hash {:016x}", sim.tick, s / 3600, s / 60 % 60, sim.hash());
    for b in &sim.bns {
        let (x, y) = b.pos.to_f32();
        println!("  {:<14} {:<7} at {:>6.0} {:>6.0}  cohesion {:.2}", b.name, b.formation.name(), x, y, b.cohesion.to_num::<f32>());
    }
    for w in &sim.works {
        println!("  {:?} {:<8} {:>3.0}% built", w.side, w.kind.name(), w.progress().to_num::<f32>() * 100.0);
    }
}

fn determinism(args: &[String]) {
    let w = Arc::new(World::generate(params(args)));
    let ticks = arg(args, "--ticks", 2_400) as u64;
    let go = |w: Arc<World>| {
        let mut sim = scenario::skeleton(w);
        for t in 0..ticks {
            if t == ticks / 3 {
                sim.apply(rl_sim::Command::SetFormation { bn: 0, formation: rl_sim::Formation::Line }).expect("valid");
            }
            sim.step();
        }
        sim
    };
    let a = go(w.clone());
    let b = go(w.clone());
    let r = Sim::replay(scenario::skeleton(w), &a.log, ticks);
    println!("twin A {:016x}\ntwin B {:016x}\nreplay {:016x}", a.hash(), b.hash(), r.hash());
    if a.hash() == b.hash() && a.hash() == r.hash() {
        println!("determinism: OK");
    } else {
        println!("determinism: MISMATCH");
        std::process::exit(1);
    }
}

fn bench(args: &[String]) {
    // `--men N`: the full battle with reserves up to N men, the general attacking.
    let men = arg(args, "--men", 0);
    let mut sim = if men > 0 {
        scenario::grand_battle(Arc::new(World::generate(params(args))), true, men as u32)
    } else {
        scenario::skeleton_world(params(args))
    };
    let n = arg(args, "--ticks", 4_000);
    let t = Instant::now();
    for _ in 0..n {
        sim.step();
    }
    let secs = t.elapsed().as_secs_f64();
    println!("{} soldiers, {} ticks in {:.2} s = {:.0} ticks/s ({:.0}x real time)", sim.soldiers.len(), n, secs, n as f64 / secs, n as f64 / secs / 4.0);
}

fn formation_arg(args: &[String], name: &str, default: Formation) -> Formation {
    match args.windows(2).find(|w| w[0] == name).map(|w| w[1].as_str()) {
        Some("line") => Formation::Line,
        Some("column") => Formation::Column,
        Some("square") => Formation::Square,
        _ => default,
    }
}

/// M1 exit measurement: how often each side holds the field.
fn duel(args: &[String]) {
    let w = Arc::new(World::generate(WorldParams { size_m: arg(args, "--size", 6_144), ..params(args) }));
    let (fa, fb) = (formation_arg(args, "--a", Formation::Line), formation_arg(args, "--b", Formation::Column));
    let (seeds, gap) = (arg(args, "--seeds", 100) as u64, arg(args, "--gap", 100));
    let (mut a, mut b, mut none) = (0, 0, 0);
    let (mut secs, mut loss_a, mut loss_b) = (0i64, 0u32, 0u32);
    for seed in 0..seeds {
        let mut sim = scenario::duel(w.clone(), seed, fa, fb, gap, args.iter().any(|a| a == "--assault"));
        match scenario::fight(&mut sim, 1800) {
            Some(Side::French) => a += 1,
            Some(Side::Allied) => b += 1,
            None => none += 1,
        }
        secs += sim.tick as i64 / rl_sim::TICKS_PER_SEC;
        loss_a += 600 - sim.standing(Side::French);
        loss_b += 600 - sim.standing(Side::Allied);
    }
    let n = seeds.max(1) as f64;
    println!(
        "{} vs {} at {gap} m over {seeds} seeds: {} wins {:.0}%, {} wins {:.0}%, undecided {:.0}%",
        fa.name(), fb.name(), fa.name(), 100.0 * a as f64 / n, fb.name(), 100.0 * b as f64 / n, 100.0 * none as f64 / n
    );
    println!(
        "  mean {:.0} s to decide; mean losses {:.0} ({}) and {:.0} ({})",
        secs as f64 / n, loss_a as f64 / n, fa.name(), loss_b as f64 / n, fb.name()
    );
}

/// M2 exit measurement: guns and cavalry against line, column and square.
fn arms(args: &[String]) {
    let w = Arc::new(World::generate(WorldParams { size_m: arg(args, "--size", 6_144), ..params(args) }));
    let seeds = arg(args, "--seeds", 100) as u64;
    let n = seeds.max(1) as f64;
    for f in [Formation::Line, Formation::Column, Formation::Square] {
        let (mut routed, mut lost, mut balls) = (0, 0u32, 0u64);
        for seed in 0..seeds {
            let mut sim = scenario::guns_vs(w.clone(), seed, f, 500);
            scenario::fight(&mut sim, 900);
            routed += sim.side_broken(Side::French) as u32;
            lost += 600 - sim.standing(Side::French);
            balls += sim.shots[Side::Allied.idx()];
        }
        println!(
            "guns at 500 m vs {:<6}: routed in {:>3.0}% of seeds within 15 min; {:.0} men lost, {:.2} per ball",
            f.name(), 100.0 * routed as f64 / n, lost as f64 / n, lost as f64 / balls.max(1) as f64
        );
    }
    for f in [Formation::Line, Formation::Column, Formation::Square] {
        let mut held = 0;
        for seed in 0..seeds {
            let mut sim = scenario::cavalry_vs(w.clone(), seed, f);
            held += (scenario::fight(&mut sim, 600) != Some(Side::Allied)) as u32;
        }
        println!("cavalry charge vs {:<6}: infantry holds in {:>3.0}% of seeds", f.name(), 100.0 * held as f64 / n);
    }
}

/// M3 exit measurement: a brigade attacked by twice its number.
fn assault(args: &[String]) {
    let w = Arc::new(World::generate(WorldParams { size_m: arg(args, "--size", 6_144), ..params(args) }));
    let seeds = arg(args, "--seeds", 50) as u64;
    for dug_in in [true, false] {
        let (mut held, mut couriers, mut lost) = (0, 0u64, 0u64);
        for seed in 0..seeds {
            let mut sim = scenario::assault_on_works(w.clone(), seed, dug_in);
            held += scenario::defenders_hold(&mut sim, 2400) as u32;
            couriers += sim.delivered;
            lost += sim.captured;
        }
        println!(
            "{}: defenders hold in {:.0}% of {seeds} seeds ({:.1} couriers delivered, {:.2} taken per battle)",
            if dug_in { "dug in " } else { "in open" },
            100.0 * held as f64 / seeds as f64,
            couriers as f64 / seeds as f64,
            lost as f64 / seeds as f64
        );
    }
}

/// M5 exit measurement: a corps on one road, and how long it takes to deploy.
fn march(args: &[String]) {
    let world = Arc::new(World::generate(params(args)));
    let divisions = arg(args, "--divisions", 4) as u32;
    let mut cm = scenario::corps_march(world, divisions);
    let men = cm.sim.soldiers.len();
    let t = Instant::now();
    let (head, all) = scenario::run_corps_march(&mut cm, 16);
    let km = cm.column_m.to_num::<f64>() / 1000.0;
    println!(
        "corps of {} units, {men} men: column {km:.1} km on the road ({:.1} km for 25,000 men, before baggage)",
        cm.sim.bns.len(),
        km * 25_000.0 / men as f64,
    );
    println!("road {:.1} km; head arrives after {:.1} h; whole corps formed after {}",
        cm.road_m.to_num::<f64>() / 1000.0,
        head.unwrap_or(f64::NAN),
        all.map_or("never (16 h cap)".to_string(), |h| format!("{h:.1} h: deploying took {:.1} h after the head arrived", h - head.unwrap_or(0.0))));
    if all.is_none() || args.iter().any(|a| a == "--verbose") {
        for (i, b) in cm.sim.bns.iter().enumerate() {
            println!(
                "  {:<22} agg {} road {:?} dest {:?} arrive {} changing {:?} pos {:?}",
                b.name,
                b.aggregated,
                cm.sim.road_left(i).map(|l| l.to_num::<i64>()),
                b.dest.map(|d| d.dist(b.pos).to_num::<i64>()),
                b.arrive.is_some(),
                b.changing.map(|c| c.1),
                b.pos.to_f32()
            );
        }
    }
    println!("simulated in {:.1} s", t.elapsed().as_secs_f64());
}

/// Two corps march toward each other; report the battle as it grows.
fn meeting(args: &[String]) {
    let world = Arc::new(World::generate(params(args)));
    let mut sim = scenario::meeting(world, arg(args, "--divisions", 2) as u32);
    let hours = arg(args, "--hours", 6);
    let t = Instant::now();
    for h in 1..=hours * 2 {
        for _ in 0..1800 * rl_sim::TICKS_PER_SEC {
            sim.step();
        }
        let count = |side: Side, f: &dyn Fn(&rl_sim::Battalion) -> bool| sim.bns.iter().filter(|b| b.side == side && f(b)).count();
        println!(
            "{:>4.1} h  French: {:>2} on road, {:>2} resolved, {:>5} standing | Allied: {:>2} on road, {:>2} resolved, {:>5} standing | shots {} / {}",
            h as f64 / 2.0,
            count(Side::French, &|b| b.road.is_some()),
            count(Side::French, &|b| !b.aggregated),
            sim.bns.iter().filter(|b| b.side == Side::French).map(|b| b.alive).sum::<u32>(),
            count(Side::Allied, &|b| b.road.is_some()),
            count(Side::Allied, &|b| !b.aggregated),
            sim.bns.iter().filter(|b| b.side == Side::Allied).map(|b| b.alive).sum::<u32>(),
            sim.shots[0],
            sim.shots[1],
        );
    }
    println!("simulated in {:.1} s", t.elapsed().as_secs_f64());
}

fn paths(args: &[String]) {
    use rl_sim::campaign::Path;
    let seeds = arg(args, "--seeds", 50) as u64;
    // S2: a duel runs to a decision or dusk; this is only a safety cap.
    let minutes = arg(args, "--minutes", 12 * 60);
    let world = Arc::new(World::generate(params(args)));
    let t = Instant::now();
    // M11: `--paths fire,light,...` (default: all five).
    let list: Vec<Path> = args
        .windows(2)
        .find(|w| w[0] == "--paths")
        .map(|w| w[1].split(',').map(|p| Path::parse(p).unwrap_or_else(|| panic!("unknown path {p}"))).collect())
        .unwrap_or_else(|| Path::ALL.to_vec());
    let stats = scenario::path_round_robin_of(world, &list, seeds, minutes * 60);
    println!("{seeds} seeds per pairing, sides alternate, fought to a decision or dusk ({} s)", t.elapsed().as_secs());
    println!(
        "{:<6} {:>6} {:>6} {:>6} {:>5} | {:>9} {:>9} {:>11} {:>11} {:>7} {:>7} | per game: {:>7} {:>7} {:>6}",
        "path", "games", "won", "lost", "win%", "musketry", "artillery", "shock routs", "fire routs", "screen", "horse/g", "musket", "guns", "shocks"
    );
    for p in list.iter().copied() {
        let s = &stats[p as usize];
        let kills = (s.musket + s.guns).max(1) as f64;
        let routs = (s.routs_shock + s.routs_fire).max(1) as f64;
        println!(
            "{:<6} {:>6} {:>6} {:>6} {:>4.0}% | {:>8.0}% {:>8.0}% {:>10.0}% {:>10.0}% {:>6.0}% {:>7.2} |           {:>7.0} {:>7.0} {:>6.1}",
            p.name(),
            s.games,
            s.won,
            s.lost,
            100.0 * s.win_share(),
            100.0 * s.musket as f64 / kills,
            100.0 * s.guns as f64 / kills,
            100.0 * s.routs_shock as f64 / routs,
            100.0 * s.routs_fire as f64 / routs,
            100.0 * s.screen_share(),
            s.horse_per_game(),
            s.musket as f64 / s.games.max(1) as f64,
            s.guns as f64 / s.games.max(1) as f64,
            s.routs_shock as f64 / s.games.max(1) as f64,
        );
    }
    for (a, b, wa, wb, n) in scenario::pairings(&stats) {
        println!("  {a} vs {b}: {wa}-{wb} ({} drawn)", n - wa - wb);
    }
}

fn campaign(args: &[String]) {
    use rl_sim::campaign::Path;
    use rl_sim::save::Save;
    let word = |name: &str, d: &str| args.windows(2).find(|w| w[0] == name).map_or(d.to_string(), |w| w[1].clone());
    let world_params = params(args);
    let (mut sim, args_used) = if let Some(path) = args.windows(2).find(|w| w[0] == "--load").map(|w| w[1].clone()) {
        let text = std::fs::read_to_string(&path).expect("read save");
        let save = Save::from_text(&text).expect("parse save");
        if let Some(why) = save.refusal() {
            eprintln!("{path}: {why}");
            std::process::exit(1);
        }
        let world = Arc::new(save.world());
        let t = Instant::now();
        let sim = scenario::load(world, &save).expect("load save");
        let ok = sim.hash() == save.hash;
        println!("loaded {path}: replayed {} commands to tick {} in {} ms; hash {}", save.log.len(), sim.tick, t.elapsed().as_millis(), if ok { "matches" } else { "DIFFERS" });
        (sim, save.args)
    } else {
        let fr = Path::parse(&word("--french", "shock")).expect("path: fire, shock or guns");
        let al = Path::parse(&word("--allied", "fire")).expect("path: fire, shock or guns");
        let island = settings(args);
        let world = Arc::new(World::generate_with(world_params, island));
        let corps = arg(args, "--corps", 1) as u32;
        let sim =
            scenario::campaign_corps(world, [fr, al], arg(args, "--divisions", 2) as u32, corps);
        let mut used = vec![
            fr.name().to_string(),
            al.name().to_string(),
            arg(args, "--divisions", 2).to_string(),
        ];
        if corps > 1 {
            used.push(format!("corps={corps}"));
        }
        // history: the island's settings ride in the save.
        if !island.to_text().is_empty() {
            used.push(format!("world={}", island.to_text()));
        }
        (sim, used)
    };
    let days = arg(args, "--days", 7) as u64;
    let end = sim.tick + days * 24 * rl_sim::campaign::HOUR;
    let t = Instant::now();
    let mut day = sim.tick / (24 * rl_sim::campaign::HOUR);
    let every_h = arg(args, "--every", 24) as u64;
    while sim.tick < end {
        sim.step();
        let d = sim.tick / (every_h * rl_sim::campaign::HOUR);
        if d != day {
            day = d;
            print_campaign_day(&sim, d);
            use std::io::Write as _;
            let _ = std::io::stdout().flush();
        }
    }
    println!("{days} days in {:.1} s; hash {:016x}", t.elapsed().as_secs_f64(), sim.hash());
    if let Some(path) = args.windows(2).find(|w| w[0] == "--save").map(|w| w[1].clone()) {
        let save = Save {
            sim: rl_sim::save::SIM_VERSION,
            scenario: "campaign".into(),
            args: args_used,
            world_seed: sim.world.params.seed,
            world_size_m: sim.world.params.size_m,
            tick: sim.tick,
            hash: sim.hash(),
            log: sim.log.clone(),
        };
        std::fs::write(&path, save.to_text()).expect("write save");
        println!("saved to {path}");
    }
}

fn print_campaign_day(sim: &Sim, d: u64) {
    let c = sim.campaign.as_ref().expect("campaign");
    print!("t {:.0} h:", sim.tick as f64 / rl_sim::campaign::HOUR as f64);
    let _ = d;
    for s in Side::BOTH {
        let i = s.idx();
        let men: u32 = sim.bns.iter().filter(|b| b.side == s).map(|b| b.alive).sum();
        let p = c.purse[i];
        print!(
            "  {} {} men, {} towns, {} raised, {} doctrines, {} straggled, purse {}r/{}m/{}p |",
            ["French", "Allied"][i],
            men,
            c.towns_held(s),
            c.raised[i],
            sim.armies[i].loadout.picked.len(),
            c.stragglers[i],
            p.recruits,
            p.money,
            p.points
        );
    }
    println!();
    if std::env::var("RL_VERBOSE").is_ok() {
        for m in &c.marshals {
            let centre = sim.army_centre(m.side).map(|p| p.to_f32());
            let obj = m.objective.map(|t| (c.towns[t as usize].name.clone(), c.towns[t as usize].pos.to_f32()));
            let roads = sim.bns.iter().filter(|b| b.side == m.side && b.road.is_some()).count();
            let moving = sim.bns.iter().filter(|b| b.side == m.side && b.dest.is_some()).count();
            let agg = sim.bns.iter().filter(|b| b.side == m.side && b.aggregated).count();
            println!("   {:?} centre {:?} objective {:?} fighting {} | road {} moving {} aggregated {}", m.side, centre, obj, m.fighting, roads, moving, agg);
        }
        for t in &c.towns {
            print!(" {}:{}{:?}", t.name, t.rank, t.owner.map(|s| s.idx()));
        }
        println!();
    }
}

/// M7: orders of battle. `new` writes an example for the world seed,
/// `check` validates and describes a file, `fight` fights it headless.
fn oob(args: &[String]) {
    use rl_sim::oob::{self, Oob};
    use rl_sim::save::Save;
    let word = |name: &str| args.windows(2).find(|w| w[0] == name).map(|w| w[1].clone());
    let read = |path: &str| -> Oob {
        let text = std::fs::read_to_string(path).unwrap_or_else(|e| {
            eprintln!("{path}: {e}");
            std::process::exit(1)
        });
        Oob::parse(&text).unwrap_or_else(|e| {
            eprintln!("{path}: {e}");
            std::process::exit(1)
        })
    };
    let wp = params(args);
    match args.get(2).map(String::as_str) {
        Some("new") => {
            let text = Oob::example(wp.seed).to_text();
            match word("--out") {
                Some(path) => {
                    std::fs::write(&path, &text).expect("write");
                    println!("wrote {path}");
                }
                None => print!("{text}"),
            }
        }
        Some("check") => {
            let path = args.get(3).expect("oob check FILE");
            let o = read(path);
            println!("{path}: valid");
            print!("{}", oob::describe(&o, wp.seed));
        }
        Some("fight") => {
            let path = args.get(3).expect("oob fight FILE");
            let o = read(path);
            let world = Arc::new(World::generate(wp));
            let mut sim = oob::battle(world, &o, wp.seed);
            let t = Instant::now();
            let v = oob::fight(&mut sim, arg(args, "--hours", 16) * 3600);
            let names = [o.armies[0].name.as_str(), o.armies[1].name.as_str()];
            match v {
                Some(v) => match (v.winner(), v.cause) {
                    (Some(w), Some(c)) => println!(
                        "{} has the field after {} min: {} {} (will {} to {})",
                        names[w.idx()],
                        (v.ended - v.began) / 240,
                        names[w.foe().idx()],
                        c.name(),
                        v.will[w.idx()],
                        v.will[w.foe().idx()]
                    ),
                    _ => println!("undecided after {} min", (v.ended - v.began) / 240),
                },
                None => println!("no decision within the time allowed"),
            }
            let lost = |s: Side| sim.bns.iter().filter(|b| b.side == s).map(|b| b.men - b.alive).sum::<u32>();
            println!(
                "losses: {} {}, {} {}; struck by their own side in the smoke: {} and {} ({:.1} s)",
                names[0],
                lost(Side::French),
                names[1],
                lost(Side::Allied),
                sim.custom.friendly_hits[0],
                sim.custom.friendly_hits[1],
                t.elapsed().as_secs_f64()
            );
            if let Some(path) = word("--save") {
                let save = Save {
                    sim: rl_sim::save::SIM_VERSION,
                    scenario: "oob".into(),
                    args: vec![o.to_arg()],
                    world_seed: sim.world.params.seed,
                    world_size_m: sim.world.params.size_m,
                    tick: sim.tick,
                    hash: sim.hash(),
                    log: sim.log.clone(),
                };
                std::fs::write(&path, save.to_text()).expect("write save");
                println!("saved to {path} (hash {:016x})", sim.hash());
            }
        }
        _ => {
            eprintln!("usage: ridgeline oob new [--out F] | check F | fight F [--hours H] [--save S]");
            std::process::exit(2);
        }
    }
}

/// M7: play a save back from its scenario and command log, keeping a
/// keyframe every few minutes; seek back to the middle and play forward
/// again; the hash at the end must match the save's both times.
fn replay(args: &[String]) {
    use rl_sim::replay::Replay;
    use rl_sim::save::Save;
    let path = args.get(2).expect("replay FILE");
    let text = std::fs::read_to_string(path).expect("read save");
    let save = Save::from_text(&text).expect("parse save");
    let world = Arc::new(save.world());
    let every = arg(args, "--every", 10) as u64;
    let t = Instant::now();
    let mut r = Replay::new(world, &save, every * 60).expect("the save's scenario");
    r.seek(save.tick);
    let first = r.sim.hash();
    let played = t.elapsed().as_secs_f64();
    let t = Instant::now();
    r.seek(save.tick / 2);
    let mid = t.elapsed().as_secs_f64();
    r.seek(save.tick);
    let second = r.sim.hash();
    println!(
        "{path}: {} ticks in {played:.1} s with {} keyframes; seek to the middle {:.2} s; hash {} then {}",
        save.tick,
        r.keyframes(),
        mid,
        if first == save.hash { "matches" } else { "DIFFERS" },
        if second == save.hash { "matches" } else { "DIFFERS" }
    );
    if first != save.hash || second != save.hash {
        std::process::exit(1);
    }
}

/// Campaigns between AIs (or an AI and a player who does nothing).
fn trial(args: &[String]) {
    use rl_sim::marshal::Brain;
    use rl_sim::trial::{Player, line, series};
    let word = |name: &str, d: &str| args.windows(2).find(|w| w[0] == name).map_or(d.to_string(), |w| w[1].clone());
    let player = |s: String| if s == "passive" { Player::Passive } else { Player::Marshal(Brain::parse(&s).expect("grand, classic or passive")) };
    let (a, b) = (player(word("--a", "grand")), player(word("--b", "passive")));
    let n = arg(args, "--seeds", 8) as u64;
    let first = arg(args, "--first", 1) as u64;
    let days = arg(args, "--days", 20) as u64;
    let seeds: Vec<u64> = (first..first + n).collect();
    let t = Instant::now();
    let results = series(&seeds, arg(args, "--size", 12_288), a, b, arg(args, "--divisions", 2) as u32, days * 24);
    println!("{} vs {}: {} campaigns, at most {days} days each ({} s)", a.name(), b.name(), results.len(), t.elapsed().as_secs());
    let (mut wa, mut wb, mut days_a) = (0, 0, 0u64);
    for r in &results {
        println!("{}", line(r));
        if let Some(s) = r.winner {
            if r.players[s.idx()] == a.name() {
                wa += 1;
                days_a += r.hours;
            } else {
                wb += 1;
            }
        }
    }
    let avg = if wa > 0 { days_a as f64 / wa as f64 / 24.0 } else { 0.0 };
    println!("{} won {wa}, {} won {wb}, undecided {} (mean {avg:.1} days to win for {})", a.name(), b.name(), results.len() - wa - wb, a.name());
}
