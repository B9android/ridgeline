//! M3: command, couriers and belief. One system for both sides.
//!
//! - **Officers** hold an intent (hold a position, attack an objective) and a
//!   personality. Every few seconds each officer's brain reads its side's
//!   belief and turns the intent into directives for its battalions. The
//!   player's army and the enemy run the same brain.
//! - **Couriers** carry directives. Within earshot (150 m) an order is given
//!   by voice; otherwise a rider leaves the officer, gallops to the battalion
//!   and can be taken if he rides too close to the enemy.
//! - **Belief**: units report what they can see; reports reach headquarters
//!   after the time a rider needs to bring them. Decisions read belief; only
//!   physics reads truth.

use crate::{Arm, Formation, Morale, Side, Sim, TICKS_PER_SEC};
use rl_core::{Fx, ONE, V2, ZERO, fx, fxi};
use rl_rules::WorkKind;

/// What an order tells a battalion to do. Carried by couriers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Directive {
    Move(V2),
    Halt,
    Form(Formation),
    Charge(u32),
    Dig(u32),
}

/// What an officer has been told to achieve.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Intent {
    /// Hold a line through `at`, facing `facing`; dig in if `dig`.
    Hold { at: V2, facing: V2, dig: bool },
    /// Take the ground at `objective`.
    Attack { objective: V2 },
}

#[derive(Clone, Debug)]
pub struct Officer {
    pub id: u32,
    pub side: Side,
    pub name: String,
    pub pos: V2,
    pub units: Vec<u32>,
    pub intent: Option<Intent>,
    /// 0..1: how readily he closes with the bayonet.
    pub aggression: Fx,
    /// 0..1: how early he forms square or halts.
    pub caution: Fx,
    /// Seconds his staff takes to turn a change into orders.
    pub staff_s: i64,
    pub next_think: u64,
    /// Last directive sent to each unit, so he doesn't send the same twice.
    pub sent: Vec<Option<Directive>>,
    /// Works he has placed for each unit.
    pub works: Vec<Vec<u32>>,
    /// Slice 1: where he has been sent to stand ([`crate::Command::Ride`]);
    /// `None`: he rides behind the centre of his command.
    pub post: Option<V2>,
    /// Whether he has been hit. A hurt officer's staff carries on, slower,
    /// and his presence no longer steadies the men.
    pub hurt: Hurt,
}

/// An officer's state after the enemy's fire.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Hurt {
    #[default]
    Fit = 0,
    Wounded = 1,
    Fallen = 2,
}

/// Slice 1: battalions within this distance of a fit officer of their side
/// feel his presence: they take fire a little better and rally sooner.
pub const PRESENCE_M: i64 = 300;
/// An officer this close to formed enemy troops is under fire.
pub const DANGER_M: i64 = 250;
/// Chance per second, per mille, that an officer under fire is hit.
pub const HIT_PER_S_PM: i64 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Courier {
    pub side: Side,
    pub pos: V2,
    pub to: u32,
    pub directive: Directive,
}

/// An enemy unit as believed at headquarters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Contact {
    pub bn: u32,
    pub kind: Arm,
    pub pos: V2,
    /// Estimated men, rounded to fifty.
    pub strength: u32,
    pub seen: u64,
    pub routing: bool,
    /// What the watcher could see of it: its formation, and whether its
    /// ranks look shaken (ragged, wavering).
    pub formation: Formation,
    pub shaken: bool,
}

/// Within this range an officer gives orders by voice.
pub const EARSHOT_M: i64 = 150;
/// Daylight sight range for spotting formed bodies.
pub const SIGHT_M: i64 = 1500;
const THINK_S: i64 = 10;
const REPORT_S: i64 = 5;
/// How long headquarters acts on a contact after it was last seen.
/// Only horse reported in the last five minutes makes a battalion form square.
const HORSE_FRESH_TICKS: u64 = 5 * 60 * TICKS_PER_SEC as u64;
pub const BELIEF_TICKS: u64 = 20 * 60 * TICKS_PER_SEC as u64;

/// Place of the `k`th of `n` battalions in lines of eight: (place in its
/// line, line, battalions in that line).
fn line_place(k: i64, n: i64) -> (i64, i64, i64) {
    let (row, col) = (k / 8, k % 8);
    let in_row = if (row + 1) * 8 <= n { 8 } else { n - row * 8 };
    (col, row, in_row)
}

impl Sim {
    /// Add an officer commanding `units`.
    #[allow(clippy::too_many_arguments)]
    pub fn add_officer(&mut self, side: Side, name: &str, pos: V2, units: Vec<u32>, aggression: Fx, caution: Fx, staff_s: i64) -> u32 {
        let id = self.officers.len() as u32;
        let n = units.len();
        self.officers.push(Officer {
            id,
            side,
            name: name.into(),
            pos,
            units,
            intent: None,
            aggression,
            caution,
            staff_s,
            next_think: 0,
            sent: vec![None; n],
            works: vec![Vec::new(); n],
            post: None,
            hurt: Hurt::Fit,
        });
        id
    }

    /// Place a finished work (scenarios: a prepared position).
    pub fn add_finished_work(&mut self, side: Side, kind: WorkKind, pos: V2, facing: V2) -> u32 {
        let need = fxi(self.rules(side).man_hours(kind));
        let id = self.works.len() as u32;
        self.works.push(crate::Work { id, side, kind, pos, facing: facing.norm(), done_mh: need, need_mh: need });
        id
    }

    /// Send `d` from `from` (a position, usually an officer's) to battalion
    /// `bn`: by voice within earshot, else by courier.
    pub(crate) fn dispatch(&mut self, side: Side, from: V2, bn: u32, d: Directive) {
        if from.dist(self.bns[bn as usize].pos) < fxi(EARSHOT_M) {
            self.obey(bn, d);
        } else {
            self.couriers.push(Courier { side, pos: from, to: bn, directive: d });
        }
    }

    /// A battalion carries out a directive that has reached it.
    pub(crate) fn obey(&mut self, bn: u32, d: Directive) {
        let b = &self.bns[bn as usize];
        if b.morale == Morale::Routing {
            return; // a routing unit hears nothing
        }
        let cmd = match d {
            Directive::Move(to) => crate::Command::MoveTo { bn, to },
            Directive::Halt => crate::Command::Halt { bn },
            Directive::Form(formation) => crate::Command::SetFormation { bn, formation },
            Directive::Charge(target) => crate::Command::Charge { bn, target },
            Directive::Dig(work) => crate::Command::Dig { bn, work },
        };
        if self.check(cmd).is_ok() {
            self.exec(cmd);
        }
    }

    /// Couriers ride; those that arrive deliver, those caught are lost.
    pub(crate) fn courier_step(&mut self) {
        let mut keep = Vec::with_capacity(self.couriers.len());
        let couriers = std::mem::take(&mut self.couriers);
        for mut c in couriers {
            let speed = self.rules(c.side).courier_speed;
            let target = self.bns[c.to as usize].pos;
            c.pos = c.pos.approach(target, speed * self.dtk());
            if c.pos.dist(target) < fxi(10) {
                self.obey(c.to, c.directive);
                self.delivered += 1;
                continue;
            }
            let danger = self
                .bns
                .iter()
                .any(|b| b.side != c.side && b.alive > 0 && b.morale != Morale::Routing && b.pos.dist(c.pos) < fxi(120));
            // M9: a quiet minute is many ticks of danger (but such a rider is rare).
            if danger && self.command_rng.chance(fx(3 * self.op_k.min(150), 1000)) {
                self.captured += 1;
                continue;
            }
            keep.push(c);
        }
        self.couriers = keep;
    }

    /// How far formed bodies are seen now: daylight or night, shortened by
    /// rain, snow and fog.
    pub fn sight_range(&self) -> Fx {
        let night = {
            // Hour of the day (the clock runs on past midnight on campaign).
            let h = self.time_of_day_s() / 3600 % 24;
            !(5..21).contains(&h)
        };
        let sight = if night { fxi(250) } else { fxi(SIGHT_M) };
        // terrain: rain, snow and fog shorten it.
        sight * self.weather.visibility()
    }

    /// Whether a watcher at `w` sees battalion `e`, with sight `sight`
    /// (from [`Sim::sight_range`]). The one rule for both sides' reports and
    /// for what the player is shown.
    pub fn sees(&self, w: V2, e: &crate::Battalion, sight: Fx) -> bool {
        // M9: most pairs are far apart; skip the smoke and the ground.
        if !w.within(e.pos, sight * fx(115, 100)) {
            return false;
        }
        let d = w.dist(e.pos);
        // Smoke on the line of sight hides men; a body this big is seen at range.
        // M7: a coat that stands out against the ground is seen further.
        d < sight * self.custom.conspicuity(e.id) * (ONE - self.smoke.obscuration(w, e.pos) * fx(8, 10)) && self.line_of_sight(w, e.pos)
    }

    /// Every few seconds, each unit reports the enemy it can see. A report
    /// reaches headquarters after a rider's journey.
    pub(crate) fn report_step(&mut self) {
        if !self.tick.is_multiple_of((REPORT_S * TICKS_PER_SEC) as u64) {
            return;
        }
        let sight = self.sight_range();
        let mut new = Vec::new();
        for side in Side::BOTH {
            let hq = self.hq_pos(side);
            let speed = self.rules(side).courier_speed;
            for e in self.bns.iter().filter(|e| e.side != side && e.alive > 0) {
                // The nearest friendly unit or officer that can see it reports it.
                let watchers = self
                    .bns
                    .iter()
                    .filter(|b| b.side == side && b.alive > 0)
                    .map(|b| b.pos)
                    .chain(self.officers.iter().filter(|o| o.side == side).map(|o| o.pos));
                let seen_from = watchers.filter(|&w| self.sees(w, e, sight)).min_by_key(|w| w.dist(hq));
                let Some(w) = seen_from else { continue };
                let delay = (w.dist(hq) / speed).to_num::<i64>() * TICKS_PER_SEC;
                let strength = (e.alive + 25) / 50 * 50;
                let c = Contact {
                    bn: e.id,
                    kind: e.kind,
                    pos: e.pos,
                    strength,
                    seen: self.tick,
                    routing: e.morale == Morale::Routing,
                    formation: e.formation,
                    shaken: e.morale >= Morale::Shaken,
                };
                new.push((side, self.tick + delay as u64, c));
            }
        }
        self.reports.extend(new);
        // Deliver the reports that have arrived.
        let tick = self.tick;
        let mut arrived = Vec::new();
        self.reports.retain(|&(s, at, c)| {
            if at <= tick {
                arrived.push((s, c));
                false
            } else {
                true
            }
        });
        for (s, c) in arrived {
            let belief = &mut self.belief[s.idx()];
            match belief.iter_mut().find(|k| k.bn == c.bn) {
                Some(k) if k.seen <= c.seen => *k = c,
                Some(_) => {}
                None => belief.push(c),
            }
        }
        // Headquarters forgets: a contact last seen twenty minutes ago is
        // no longer acted on, and a unit known destroyed is struck off.
        let bns = &self.bns;
        for belief in &mut self.belief {
            belief.retain(|k| tick.saturating_sub(k.seen) < BELIEF_TICKS && bns[k.bn as usize].alive > 0);
        }
    }

    /// Where a side's headquarters is: its first officer, else its first unit.
    pub fn hq_pos(&self, side: Side) -> V2 {
        self.officers
            .iter()
            .find(|o| o.side == side)
            .map(|o| o.pos)
            .or_else(|| self.bns.iter().find(|b| b.side == side).map(|b| b.pos))
            .unwrap_or(V2::ZERO)
    }

    /// Officers ride with their command and, every few seconds, think.
    pub(crate) fn officer_step(&mut self) {
        for o in 0..self.officers.len() {
            // Ride 60 m behind the centre of the units still standing.
            let off = &self.officers[o];
            let live: Vec<&crate::Battalion> = off.units.iter().map(|&u| &self.bns[u as usize]).filter(|b| b.alive > 0).collect();
            if let Some(post) = off.post {
                // Sent to a post: he rides there and stays.
                let speed = self.rules(off.side).courier_speed;
                self.officers[o].pos = self.officers[o].pos.approach(post, speed * self.dtk());
            } else if !live.is_empty() {
                let n = fxi(live.len() as i64);
                let c = live.iter().fold(V2::ZERO, |a, b| a + b.pos.scale(ONE / n));
                let f = live.iter().fold(V2::ZERO, |a, b| a + b.facing).norm();
                let spot = c - f.scale(fxi(60));
                let speed = self.rules(off.side).courier_speed;
                self.officers[o].pos = self.officers[o].pos.approach(spot, speed * self.dtk());
            }
            if self.tick.is_multiple_of(TICKS_PER_SEC as u64) {
                self.officer_risk(o);
            }
            if self.tick >= self.officers[o].next_think {
                self.officers[o].next_think = self.tick + (THINK_S * TICKS_PER_SEC) as u64;
                self.think(o);
            }
        }
    }

    /// Once a second: an officer close to formed enemy troops may be hit.
    /// Each hit doubles the time his staff takes; a second hit, or one in
    /// three, kills him. The men lose his presence either way. The draw is a hash of the seed,
    /// the officer and the second, so it needs no stored generator.
    fn officer_risk(&mut self, o: usize) {
        let off = &self.officers[o];
        if off.hurt == Hurt::Fallen {
            return;
        }
        let danger = fxi(DANGER_M);
        let under_fire = self.bns.iter().any(|e| e.side != off.side && e.alive > 0 && e.morale != Morale::Routing && !e.aggregated && e.pos.within(off.pos, danger));
        if !under_fire {
            return;
        }
        let draw = rl_core::mix64(rl_core::stream_seed(self.seed, rl_core::Stream::Command, 0x6E4E_0000 + o as u64) ^ self.tick);
        if draw % 1000 >= HIT_PER_S_PM as u64 {
            return;
        }
        // One hit in three is mortal; a wounded man hit again falls.
        let mortal = (draw / 1000) % 3 == 0;
        let off = &mut self.officers[o];
        off.hurt = if mortal || off.hurt == Hurt::Wounded { Hurt::Fallen } else { Hurt::Wounded };
        // His staff carries on without him, more slowly with each blow.
        off.staff_s *= 2;
    }

    /// Whether a fit officer of `side` is within presence of `pos`.
    pub fn in_presence(&self, side: Side, pos: V2) -> bool {
        self.officers.iter().any(|o| o.side == side && o.hurt == Hurt::Fit && o.pos.within(pos, fxi(PRESENCE_M)))
    }

    /// Give an officer a new intent. His staff need time before orders flow.
    pub(crate) fn set_intent(&mut self, officer: u32, intent: Intent) {
        // M11: a chief of staff shortens the turnaround.
        let pct = self.rules(self.officers[officer as usize].side).staff_pct;
        let o = &mut self.officers[officer as usize];
        o.intent = Some(intent);
        o.next_think = self.tick + (o.staff_s * pct / 100 * TICKS_PER_SEC) as u64;
    }

    fn send_once(&mut self, o: usize, k: usize, d: Directive) {
        let same = match (self.officers[o].sent[k], d) {
            // A new destination within 25 m of the last is not worth a rider.
            (Some(Directive::Move(a)), Directive::Move(b)) => a.dist(b) < fxi(25),
            (last, d) => last == Some(d),
        };
        if same {
            return;
        }
        self.officers[o].sent[k] = Some(d);
        let (side, pos, bn) = (self.officers[o].side, self.officers[o].pos, self.officers[o].units[k]);
        self.dispatch(side, pos, bn, d);
    }

    /// The officer brain: belief and intent in, directives out.
    fn think(&mut self, o: usize) {
        let Some(intent) = self.officers[o].intent else { return };
        let side = self.officers[o].side;
        let caution = self.officers[o].caution;
        let aggression = self.officers[o].aggression;
        let belief: Vec<Contact> = self.belief[side.idx()].iter().copied().filter(|c| !c.routing).collect();
        let units = self.officers[o].units.clone();
        let now = self.tick;
        let n = units.len() as i64;
        for (k, &u) in units.iter().enumerate() {
            let b = &self.bns[u as usize];
            // Officers command men on the ground; columns on the march keep marching.
            if b.alive == 0 || b.morale == Morale::Routing || b.kind != Arm::Infantry || b.aggregated || b.road.is_some() {
                continue;
            }
            let (pos, formation, frontage) = (b.pos, b.formation, b.slots.line_frontage());
            // Horse seen near: form square, sooner for a careful officer.
            let horse_near = belief
                .iter()
                .any(|c| c.kind == Arm::Cavalry && now.saturating_sub(c.seen) < HORSE_FRESH_TICKS && c.pos.dist(pos) < fxi(150) + caution * fxi(250));
            if horse_near {
                if formation != Formation::Square {
                    self.send_once(o, k, Directive::Form(Formation::Square));
                }
                continue;
            }
            match intent {
                Intent::Hold { at, facing, dig } => {
                    let right = V2::local_to_world(facing, ONE, ZERO);
                    // Eight battalions to a line; more stand in a second
                    // line 200 m behind (a corps does not hold 4 km of front).
                    let (col, row, in_row) = line_place(k as i64, n);
                    let slot = at + right.scale((frontage + fxi(30)) * (fxi(2 * col - (in_row - 1)) / fxi(2))) - facing.scale(fxi(200 * row));
                    if formation != Formation::Line {
                        self.send_once(o, k, Directive::Form(Formation::Line));
                    } else if pos.dist(slot) > fxi(15) {
                        self.send_once(o, k, Directive::Move(slot));
                    } else if dig {
                        // A trench every 20 m along the battalion's front.
                        if self.officers[o].works[k].is_empty() && self.rules(side).can_build(WorkKind::Trench) {
                            let count = (frontage / fxi(20)).to_num::<i64>().max(1);
                            for i in 0..count {
                                let along = fxi(20) * fxi(i) - frontage / fxi(2) + fxi(10);
                                let p = slot + right.scale(along) + facing.scale(fxi(4));
                                let cmd = crate::Command::PlaceWork { side, kind: WorkKind::Trench, pos: p, facing };
                                if self.check(cmd).is_ok() {
                                    let id = self.works.len() as u32;
                                    self.exec(cmd);
                                    self.officers[o].works[k].push(id);
                                }
                            }
                        }
                        let next = self.officers[o].works[k].iter().copied().find(|&w| !self.works[w as usize].complete());
                        if let Some(w) = next {
                            self.send_once(o, k, Directive::Dig(w));
                        }
                    }
                }
                Intent::Attack { objective } => {
                    let to_obj = (objective - pos).norm();
                    let right = V2::local_to_world(to_obj, ONE, ZERO);
                    let (col, row, in_row) = line_place(k as i64, n);
                    let target = objective + right.scale(fxi(120) * (fxi(2 * col - (in_row - 1)) / fxi(2))) - to_obj.scale(fxi(150 * row));
                    let enemy = belief.iter().map(|c| c.pos.dist(pos)).min().unwrap_or(fxi(10_000));
                    // Men who have shot away their cartridges can only go in
                    // with the bayonet.
                    let (first, men) = (b.first as usize, b.men as usize);
                    let standing = (first..first + men).filter(|&i| self.soldiers.state[i] == crate::SoldierState::Ok);
                    let (mut up, mut dry) = (0, 0);
                    for i in standing {
                        up += 1;
                        if self.soldiers.ammo[i] == 0 {
                            dry += 1;
                        }
                    }
                    let spent = up > 0 && dry * 10 >= up * 7;
                    // An aggressive officer goes in with the bayonet in column;
                    // a careful one advances in line, where a round shot takes
                    // two men instead of a file of twelve (S2), and fights it
                    // out with musketry.
                    let deploy = aggression < fx(5, 10) && !spent;
                    if deploy {
                        if formation != Formation::Line {
                            self.send_once(o, k, Directive::Form(Formation::Line));
                        } else if enemy > fxi(130) {
                            self.send_once(o, k, Directive::Move(pos + to_obj.scale(enemy - fxi(110))));
                        }
                    } else if formation != Formation::Column {
                        self.send_once(o, k, Directive::Form(Formation::Column));
                    } else if pos.dist(target) > fxi(15) && b.dest.is_none() && b.morale == Morale::Steady {
                        self.officers[o].sent[k] = None; // re-send: the last push was stopped
                        self.send_once(o, k, Directive::Move(target));
                    } else if pos.dist(target) > fxi(15) {
                        self.send_once(o, k, Directive::Move(target));
                    }
                }
            }
        }
    }
}
