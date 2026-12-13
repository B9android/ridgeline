//! The training ground: small drills that test one mechanic at a time.
//!
//! Each [`Drill`] is a tiny scenario on the training ground's own map
//! ([`ground`]; `rl_world::training`), or on any island: one battalion on a
//! parade ground, a firing range with an unkillable training dummy, a march
//! round a pond, a river crossing, two battalions passing each other, a
//! musket duel. Each has pass criteria written as tests
//! (`crates/rl_sim/tests/training.rs`), so a mechanic is proven in isolation
//! before the next stage builds on it. `docs/TRAINING.md` is the programme:
//! the stages, what each must show, and which are still failing.
//!
//! The same drills are the start of the tutorial: `rl_game --scenario
//! training --drill range` plays one.

use crate::{Army, ClockParams, Command, FireMode, Formation, Side, Sim, SoldierState};
use rl_core::{Fx, ONE, StateHasher, V2, ZERO, fx, fxi};
use rl_rules::Loadout;
use rl_world::{Ground, World};
use std::sync::{Arc, OnceLock};

/// The training ground's map (`World::training_ground`), laid once and shared.
pub fn ground() -> Arc<World> {
    static GROUND: OnceLock<Arc<World>> = OnceLock::new();
    GROUND.get_or_init(|| Arc::new(World::training_ground())).clone()
}

/// One drill on the training ground.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Drill {
    /// One battalion marches 300 m in column and halts, dressed.
    Parade,
    /// One battalion in line forms square, then line again.
    Formations,
    /// One battalion fires at a row of training dummies 100 m off.
    Range,
    /// March to the far side of a pond: the way is round it, not through.
    Pond,
    /// March to the far bank of a river: the way is over the bridge.
    River,
    /// Two friendly battalions in column swap places head-on.
    Passing,
    /// Two equal battalions in line, 150 m apart, fire by volley.
    Volley,
}

impl Drill {
    pub const ALL: [Drill; 7] =
        [Drill::Parade, Drill::Formations, Drill::Range, Drill::Pond, Drill::River, Drill::Passing, Drill::Volley];

    /// The name on the command line and in saves.
    pub fn name(self) -> &'static str {
        match self {
            Drill::Parade => "parade",
            Drill::Formations => "formations",
            Drill::Range => "range",
            Drill::Pond => "pond",
            Drill::River => "river",
            Drill::Passing => "passing",
            Drill::Volley => "volley",
        }
    }

    pub fn parse(s: &str) -> Option<Drill> {
        Drill::ALL.into_iter().find(|d| d.name() == s)
    }

    /// Title, as the menu and the tutorial show it.
    pub fn title(self) -> &'static str {
        match self {
            Drill::Parade => "The parade ground",
            Drill::Formations => "Forming square",
            Drill::Range => "The firing range",
            Drill::Pond => "Round the pond",
            Drill::River => "Over the bridge",
            Drill::Passing => "Passing on the road",
            Drill::Volley => "The musket duel",
        }
    }

    /// What the drill asks of the player, in a line.
    pub fn brief(self) -> &'static str {
        match self {
            Drill::Parade => "March your battalion to the far marker and halt it there, dressed in its ranks.",
            Drill::Formations => "Form square (3), then line (1) again. Watch how long the men take to find their places.",
            Drill::Range => "Your battalion fires on the straw men ahead. Try fire at will, by volley and by rank (V).",
            Drill::Pond => "March to the far side of the pond. Men cannot wade a lake: they must go round.",
            Drill::River => "March to the far bank. The river is too deep to wade: use the bridge.",
            Drill::Passing => "Two of your battalions swap places. Ranks must not pass through one another.",
            Drill::Volley => "Line against line at 150 m, both firing by volley. Hold until the enemy breaks.",
        }
    }
}

/// Training-ground state on the sim: which units are dummies and what has
/// struck them. `None` outside the training ground.
#[derive(Clone, Debug)]
pub struct Training {
    pub drill: Drill,
    /// Units that are training dummies: they never fall, fire or waver.
    pub dummies: Vec<u32>,
    /// Balls that would have struck a man of a dummy.
    pub dummy_hits: u32,
    /// Where the drill wants the player's unit to go (a marker), if anywhere.
    pub goal: Option<V2>,
}

impl Training {
    pub(crate) fn hash_into(&self, h: &mut StateHasher) {
        h.u64(self.drill as u64);
        h.u64(self.dummy_hits as u64);
        for &d in &self.dummies {
            h.u64(d as u64);
        }
    }
}

impl Sim {
    /// Whether unit `bn` is a training dummy.
    pub fn is_dummy(&self, bn: usize) -> bool {
        self.training.as_ref().is_some_and(|t| t.dummies.contains(&(bn as u32)))
    }

    /// Make a unit a training dummy: it carries no cartridges, and balls
    /// that strike it are counted instead of felling men.
    fn make_dummy(&mut self, bn: u32) {
        let b = &self.bns[bn as usize];
        for k in b.first as usize..(b.first + b.men) as usize {
            self.soldiers.ammo[k] = 0;
        }
        if let Some(t) = self.training.as_mut() {
            t.dummies.push(bn);
        }
    }
}

/// What a range card says: rounds fired, hits on the dummies.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RangeCard {
    /// Cartridges the battalion has spent (misfires included).
    pub rounds: u32,
    /// Balls that struck a dummy.
    pub hits: u32,
}

impl RangeCard {
    pub fn hit_pct(&self) -> f64 {
        if self.rounds == 0 { 0.0 } else { self.hits as f64 * 100.0 / self.rounds as f64 }
    }
}

/// The range card for battalion `bn` (the only shooter on the range).
pub fn range_card(sim: &Sim, bn: u32) -> RangeCard {
    let b = &sim.bns[bn as usize];
    let full = sim.rules(b.side).cartridges;
    let rounds = (b.first..b.first + b.men).map(|k| full.saturating_sub(sim.soldiers.ammo[k as usize] as u32)).sum();
    RangeCard { rounds, hits: sim.training.as_ref().map_or(0, |t| t.dummy_hits) }
}

/// Men of `bn` standing more than `tol` metres from their place in its
/// formation (the drill's "dressed" check).
pub fn men_off_slots(sim: &Sim, bn: u32, tol: Fx) -> u32 {
    let b = &sim.bns[bn as usize];
    (0..b.men)
        .filter(|&s| {
            let k = (b.first + s) as usize;
            if sim.soldiers.state[k] != SoldierState::Ok {
                return false;
            }
            let (r, f) = b.slots.slot(b.formation, sim.soldiers.slot[k]);
            let want = b.pos + V2::local_to_world(b.facing, r, f);
            sim.soldiers.pos[k].dist(want) > tol
        })
        .count() as u32
}

/// Water no formed body of men can wade: sea, lake, or a river too deep to
/// ford (the world's going there is 20% or less).
pub fn deep_water(world: &World, p: V2) -> bool {
    match world.ground_at(p) {
        Ground::Sea | Ground::Lake => true,
        Ground::River => world.going_percent(p) <= 20,
        _ => false,
    }
}

/// Men of `bn` standing in deep water now.
pub fn men_in_deep_water(sim: &Sim, bn: u32) -> u32 {
    let b = &sim.bns[bn as usize];
    (b.first..b.first + b.men)
        .filter(|&k| sim.soldiers.state[k as usize] == SoldierState::Ok && deep_water(&sim.world, sim.soldiers.pos[k as usize]))
        .count() as u32
}

/// Pairs of men of two different units closer than `gap` metres: ranks that
/// have walked into or through each other. Counts each man of `a` once.
pub fn men_overlapping(sim: &Sim, a: u32, b: u32, gap: Fx) -> u32 {
    let (ba, bb) = (&sim.bns[a as usize], &sim.bns[b as usize]);
    // Cheap reject: the units' men are all within a few hundred metres of
    // their centres.
    if ba.pos.dist(bb.pos) > fxi(400) {
        return 0;
    }
    let gap2 = gap * gap;
    let ok = |k: u32| sim.soldiers.state[k as usize] == SoldierState::Ok;
    (ba.first..ba.first + ba.men)
        .filter(|&i| ok(i))
        .filter(|&i| {
            let p = sim.soldiers.pos[i as usize];
            (bb.first..bb.first + bb.men).any(|j| ok(j) && (sim.soldiers.pos[j as usize] - p).len_sq() < gap2)
        })
        .count() as u32
}

/// Ground a battalion can form on: dry, firm enough to drill on, no houses.
fn open_dry(world: &World, p: V2, r: i64) -> bool {
    (-2..=2i64).all(|i| {
        (-2..=2i64).all(|j| {
            let q = p + V2::from_int(i * r / 2, j * r / 2);
            !deep_water(world, q) && !matches!(world.ground_at(q), Ground::Town | Ground::Fort | Ground::River) && world.going_percent(q) >= 75
        })
    })
}

/// Fraction of the straight line from `a` to `b` that is deep water, in
/// 4 m samples.
fn water_on_line(world: &World, a: V2, b: V2) -> i64 {
    let len: i64 = a.dist(b).to_num();
    (0..=len / 4).filter(|i| deep_water(world, a + (b - a).scale(fx(i * 4, len.max(1))))).count() as i64 * 4
}

/// A start and a goal either side of a pond, each on open dry ground, with
/// 40 to 600 m of lake on the straight line between them.
pub fn pond_site(world: &World) -> Option<(V2, V2)> {
    let dirs = [(1, 0), (0, 1), (1, 1), (1, -1), (2, 1), (1, 2), (2, -1), (1, -2)];
    for lake in &world.lakes {
        if !(30..=4000).contains(&lake.cells) {
            continue;
        }
        let c = V2::from_int(lake.cx as i64, lake.cy as i64);
        if world.ground_at(c) != Ground::Lake {
            continue;
        }
        for (dx, dy) in dirs {
            let d = V2::from_int(dx, dy).norm();
            // Walk out from the middle to the first dry ground each way.
            let shore = |s: Fx| (1..200i64).map(|i| c + d.scale(s * fxi(i * 8))).find(|&p| !deep_water(world, p));
            let (Some(s1), Some(s2)) = (shore(-ONE), shore(ONE)) else { continue };
            for off in [120, 200, 300] {
                let (start, goal) = (s1 - d.scale(fxi(off)), s2 + d.scale(fxi(off)));
                let wet = water_on_line(world, start, goal);
                if (40..=600).contains(&wet) && open_dry(world, start, 80) && open_dry(world, goal, 80) {
                    return Some((start, goal));
                }
            }
        }
    }
    None
}

/// A start and a goal either side of a river, each on open dry ground, the
/// straight line between them crossing deep water and a bridge within 400 m.
pub fn river_site(world: &World) -> Option<(V2, V2)> {
    for br in &world.bridges {
        let at = V2::from_int(br.x as i64, br.y as i64);
        let road = V2::new(fx(br.dx as i64, 1024), fx(br.dy as i64, 1024)).norm();
        let side = road.perp();
        let half = fxi(br.len_m as i64 / 2 + 140);
        for off in [200i64, -200, 300, -300] {
            let start = at - road.scale(half) + side.scale(fxi(off));
            let goal = at + road.scale(half) + side.scale(fxi(off));
            if water_on_line(world, start, goal) >= 12 && open_dry(world, start, 80) && open_dry(world, goal, 80) {
                return Some((start, goal));
            }
        }
    }
    None
}

fn armies() -> [Army; 2] {
    let base = Loadout::new(&[], 0).expect("empty loadout");
    [
        Army { name: "French".into(), rules: base.rules(), loadout: base.clone() },
        Army { name: "Allied".into(), rules: base.rules(), loadout: base },
    ]
}

/// Build a drill. The player's units are French and come first (unit 0).
/// `None` if this island has no ground for it (no pond, no bridged river).
pub fn drill(world: Arc<World>, d: Drill) -> Option<Sim> {
    let mut sim = Sim::new(world.clone(), ClockParams { start_s: 10 * 3600, day_of_year: 169, latitude_e2: 5068 }, armies());
    sim.training = Some(Training { drill: d, dummies: Vec::new(), dummy_hits: 0, goal: None });
    let (site, dir) = crate::scenario::open_ground(&world, 600);
    let right = V2::local_to_world(dir, ONE, ZERO);
    let goal = match d {
        Drill::Parade => {
            sim.add_battalion(Side::French, "1er Bataillon", site, dir, Formation::Column, 6, 100);
            Some(site + dir.scale(fxi(300)))
        }
        Drill::Formations => {
            sim.add_battalion(Side::French, "1er Bataillon", site, dir, Formation::Line, 6, 100);
            None
        }
        Drill::Range => {
            sim.add_battalion(Side::French, "1er Bataillon", site, dir, Formation::Line, 6, 100);
            // A row of straw men in coats, a company's frontage, 100 m off.
            let id = sim.add_battalion(Side::Allied, "Training dummies", site + dir.scale(fxi(100)), -dir, Formation::Line, 6, 100);
            sim.make_dummy(id);
            None
        }
        Drill::Pond | Drill::River => {
            let (start, goal) = if d == Drill::Pond { pond_site(&world)? } else { river_site(&world)? };
            let facing = (goal - start).norm();
            sim.add_battalion(Side::French, "1er Bataillon", start, facing, Formation::Column, 6, 100);
            // The smoke grid and the camera centre on the first unit.
            Some(goal)
        }
        Drill::Passing => {
            let a = site - right.scale(fxi(10));
            let b = site + dir.scale(fxi(300)) + right.scale(fxi(10));
            sim.add_battalion(Side::French, "1er Bataillon", a, dir, Formation::Column, 6, 100);
            sim.add_battalion(Side::French, "2e Bataillon", b, -dir, Formation::Column, 6, 100);
            None
        }
        Drill::Volley => {
            let a = sim.add_battalion(Side::French, "1er Bataillon", site, dir, Formation::Line, 6, 100);
            let b = sim.add_battalion(Side::Allied, "1/33rd Foot", site + dir.scale(fxi(150)), -dir, Formation::Line, 6, 100);
            for bn in [a, b] {
                sim.apply(Command::SetFire { bn, mode: FireMode::Volley }).expect("fire control");
            }
            None
        }
    };
    if let Some(t) = sim.training.as_mut() {
        t.goal = goal;
    }
    Some(sim)
}

/// The orders a drill's own test gives: march to the goal, swap places, and
/// so on. The game leaves them to the player.
pub fn standard_orders(sim: &mut Sim) {
    let Some(t) = sim.training.clone() else { return };
    match t.drill {
        Drill::Parade | Drill::Pond | Drill::River => {
            if let Some(g) = t.goal {
                sim.apply(Command::MoveTo { bn: 0, to: g }).expect("move");
            }
        }
        Drill::Formations => {
            sim.apply(Command::SetFormation { bn: 0, formation: Formation::Square }).expect("square");
        }
        Drill::Passing => {
            let (a, b) = (sim.bns[0].pos, sim.bns[1].pos);
            sim.apply(Command::MoveTo { bn: 0, to: b }).expect("move");
            sim.apply(Command::MoveTo { bn: 1, to: a }).expect("move");
        }
        Drill::Range | Drill::Volley => {}
    }
}

/// Seconds of sim, stepping, until `done` or `max_s`; the seconds it took.
pub fn run_until(sim: &mut Sim, max_s: i64, mut done: impl FnMut(&Sim) -> bool) -> Option<i64> {
    for t in 0..max_s * crate::TICKS_PER_SEC {
        if done(sim) {
            return Some(t / crate::TICKS_PER_SEC);
        }
        sim.step();
    }
    None
}

/// Practice tools: what the training ground lets the player do that a
/// battle does not. Logged commands like any other, so a drill with tools
/// used still saves and replays exactly. Refused outside the training
/// ground (`Rejection::NotTraining`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Practice {
    /// Put a fresh unit on the field: a battalion of foot (600 men in
    /// line), a regiment of horse (4 squadrons of 120) or a battery (6 guns).
    Spawn { side: Side, kind: crate::Arm, at: V2, facing: V2 },
    /// Put up a row of straw men: a training dummy of 600 in line.
    Dummy { at: V2, facing: V2 },
    /// Set the clock to this hour of the same day (0 to 23).
    Hour { hour: u8 },
    /// Hold this sky (`weather::Sky::ALL[sky]`).
    Sky { sky: u8 },
    /// Every man of the unit back on his feet with full cartridges, the unit
    /// steady and in good order.
    Refill { bn: u32 },
    /// Take the unit off the field.
    Remove { bn: u32 },
}

impl Practice {
    /// The text a save writes (after `practice `).
    pub fn encode(&self) -> String {
        let v = |p: V2| format!("{} {}", p.x.to_bits(), p.y.to_bits());
        match *self {
            Practice::Spawn { side, kind, at, facing } => format!("spawn {} {} {} {}", side as u8, kind as u8, v(at), v(facing)),
            Practice::Dummy { at, facing } => format!("dummy {} {}", v(at), v(facing)),
            Practice::Hour { hour } => format!("hour {hour}"),
            Practice::Sky { sky } => format!("sky {sky}"),
            Practice::Refill { bn } => format!("refill {bn}"),
            Practice::Remove { bn } => format!("remove {bn}"),
        }
    }

    /// Read what `encode` wrote.
    pub fn decode(words: &[&str]) -> Option<Practice> {
        let n = |i: usize| words.get(i)?.parse::<i64>().ok();
        let v = |i: usize| Some(V2::new(Fx::from_bits(n(i)?), Fx::from_bits(n(i + 1)?)));
        let side = |i: usize| match n(i)? {
            0 => Some(Side::French),
            1 => Some(Side::Allied),
            _ => None,
        };
        let kind = |i: usize| match n(i)? {
            0 => Some(crate::Arm::Infantry),
            1 => Some(crate::Arm::Cavalry),
            2 => Some(crate::Arm::Artillery),
            _ => None,
        };
        Some(match *words.first()? {
            "spawn" => Practice::Spawn { side: side(1)?, kind: kind(2)?, at: v(3)?, facing: v(5)? },
            "dummy" => Practice::Dummy { at: v(1)?, facing: v(3)? },
            "hour" => Practice::Hour { hour: n(1)?.try_into().ok()? },
            "sky" => Practice::Sky { sky: n(1)?.try_into().ok()? },
            "refill" => Practice::Refill { bn: n(1)?.try_into().ok()? },
            "remove" => Practice::Remove { bn: n(1)?.try_into().ok()? },
            _ => return None,
        })
    }
}

impl Sim {
    pub(crate) fn check_practice(&self, p: Practice) -> Result<(), crate::Rejection> {
        use crate::Rejection;
        if self.training.is_none() {
            return Err(Rejection::NotTraining);
        }
        match p {
            Practice::Refill { bn } | Practice::Remove { bn } if bn as usize >= self.bns.len() => Err(Rejection::NoSuchUnit),
            Practice::Hour { hour } if hour > 23 => Err(Rejection::NotTraining),
            Practice::Sky { sky } if sky as usize >= crate::weather::Sky::ALL.len() => Err(Rejection::NotTraining),
            Practice::Spawn { at, .. } | Practice::Dummy { at, .. } if deep_water(&self.world, at) => Err(Rejection::BadGround),
            _ => Ok(()),
        }
    }

    pub(crate) fn exec_practice(&mut self, p: Practice) {
        use crate::Arm;
        match p {
            Practice::Spawn { side, kind, at, facing } => {
                let n = self.bns.iter().filter(|b| b.side == side && b.kind == kind).count() + 1;
                let ord = crate::ordinal(n);
                let (name, companies, per) = match (kind, side) {
                    (Arm::Infantry, Side::French) => (format!("{ord} Bataillon"), 6, 100),
                    (Arm::Infantry, Side::Allied) => (format!("{ord} Battalion of Foot"), 6, 100),
                    (Arm::Cavalry, Side::French) => (format!("{ord} Hussards"), 4, 120),
                    (Arm::Cavalry, Side::Allied) => (format!("{ord} Light Dragoons"), 4, 120),
                    (Arm::Artillery, Side::French) => (format!("{ord} Batterie"), 6, 8),
                    (Arm::Artillery, Side::Allied) => (format!("{ord} Battery"), 6, 8),
                };
                self.add_unit(side, kind, &name, at, facing, Formation::Line, companies, per);
            }
            Practice::Dummy { at, facing } => {
                let id = self.add_battalion(Side::Allied, "Training dummies", at, facing, Formation::Line, 6, 100);
                self.make_dummy(id);
            }
            Practice::Hour { hour } => {
                let now = self.time_of_day_s();
                let day = now - now.rem_euclid(86_400);
                self.clock.start_s = day + hour as i64 * 3600 - self.tick as i64 / crate::TICKS_PER_SEC;
            }
            Practice::Sky { sky } => self.enable_weather(Some(crate::weather::Sky::ALL[sky as usize])),
            Practice::Refill { bn } => {
                let dummy = self.is_dummy(bn as usize);
                let b = &self.bns[bn as usize];
                let (first, men, side, kind, per) = (b.first as usize, b.men as usize, b.side, b.kind, b.slots.per_company);
                let full = self.rules(side).cartridges as u16;
                for k in first..first + men {
                    if self.soldiers.state[k] == SoldierState::Down {
                        self.soldiers.state[k] = SoldierState::Ok;
                    }
                    self.soldiers.reload[k] = 0;
                    self.soldiers.ammo[k] = match kind {
                        _ if dummy => 0,
                        Arm::Infantry => full,
                        Arm::Artillery if (k - first) as u32 % per == 0 => crate::artillery::GUN_ROUNDS,
                        _ => self.soldiers.ammo[k],
                    };
                }
                let alive = (first..first + men).filter(|&k| self.soldiers.state[k] == SoldierState::Ok).count() as u32;
                let b = &mut self.bns[bn as usize];
                b.alive = alive;
                b.closed = alive;
                b.resolve = ONE;
                b.cohesion = fx(9, 10);
                b.suppression = ZERO;
                b.morale = crate::Morale::Steady;
                b.charge = None;
                b.dest = None;
            }
            Practice::Remove { bn } => {
                let b = &self.bns[bn as usize];
                let (first, men) = (b.first as usize, b.men as usize);
                for k in first..first + men {
                    self.soldiers.state[k] = SoldierState::Gone;
                }
                let b = &mut self.bns[bn as usize];
                b.alive = 0;
                b.dest = None;
                b.charge = None;
                b.target = None;
            }
        }
    }
}
