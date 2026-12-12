//! M9: the army's tail. Baggage trains, bread in the packs, shoes, gun
//! teams, forced marches, and the men who fall out on the road and come back.
//!
//! - **Baggage trains** (mechanics 11, 57) are entities: each corps has one.
//!   A train follows its corps by road a little behind, carrying bread,
//!   cartridges and shoes it takes in at its own depots. A battalion near
//!   its train is supplied as if near a depot. Camp followers ride with it:
//!   they slow it, but battalions fed from it recover faster in camp, until
//!   they are cut loose. An enemy that reaches an unguarded train takes it,
//!   and the battalions that took it break ranks to plunder unless an
//!   officer is with them.
//! - **Four days' bread** (55): out of reach of supply, men eat what they
//!   carry before they go hungry. Packs hold a day's bread; a battalion in
//!   supply can be issued four.
//! - **Shoes** (56) wear out with the road, faster in mud. Barefoot
//!   battalions march slower and men fall out.
//! - **The forced march** (54): half as fast again, but men fall out along
//!   the road and the rest arrive tired.
//! - **Stragglers come back** (12): men who fell out from hunger, bare feet
//!   or a forced march rejoin over a day or two, fed and out of reach of the
//!   enemy, unless enemy horse sweeps them up.
//! - **Horses make the battery** (34): a battery's teams starve without
//!   forage and die; a battery without enough teams cannot move.
//!
//! All of it runs hourly except trains' movement, which runs each step.

use crate::roads::Route;
use crate::{Arm, Morale, Side, Sim, SoldierState};
use rl_core::{Fx, ONE, StateHasher, V2, ZERO, fx, fxi};

/// A battalion this close to its side's train draws from it.
pub const TRAIN_FEED_M: i64 = 2_500;
/// A train keeps about this far behind its corps' officer.
pub const TRAIN_TRAIL_M: i64 = 1_500;
/// An enemy this close to a train with no friend near takes it.
pub const TAKE_M: i64 = 250;
/// Friends this close guard a train.
pub const GUARD_M: i64 = 500;
/// Battalions this close to a taken train plunder it.
pub const PLUNDER_M: i64 = 600;
/// Bread a pack holds by default, and when issued for a manoeuvre: days.
pub const PACK_DAYS: i64 = 1;
pub const ISSUED_DAYS: i64 = 4;
/// Shoes last about this many kilometres of road.
pub const SHOE_KM: i64 = 500;
/// Horses a gun needs to move, and a battery's full teams per gun.
pub const HORSES_TO_MOVE: u32 = 4;
pub const HORSES_PER_GUN: u32 = 8;

/// A corps' baggage train.
#[derive(Clone, Debug)]
pub struct Train {
    pub side: Side,
    /// The officer whose corps it follows.
    pub officer: u32,
    pub pos: V2,
    /// Road it is on, and how far along it.
    pub route: Option<(Route, Fx)>,
    /// Stores: man-days of bread, cartridges, pairs of shoes.
    pub bread: u32,
    pub cartridges: u32,
    pub shoes: u32,
    /// Sutlers, wives and canteens: slower, but the men recover faster.
    pub followers: bool,
    /// Taken by the enemy (and plundered): gone.
    pub taken: bool,
}

impl Train {
    pub const FULL_BREAD: u32 = 40_000;
    pub const FULL_CARTRIDGES: u32 = 200_000;
    pub const FULL_SHOES: u32 = 3_000;
    /// M11: a full load for a side whose wagons carry `train_pct` of the
    /// standard: (bread, cartridges).
    pub fn full_load(train_pct: i64) -> (u32, u32) {
        let k = train_pct.max(0) as u64;
        ((Train::FULL_BREAD as u64 * k / 100) as u32, (Train::FULL_CARTRIDGES as u64 * k / 100) as u32)
    }
    /// Wagon pace on the road, m/s (with followers, slower).
    pub fn pace(&self) -> Fx {
        if self.followers { fx(55, 100) } else { fx(75, 100) }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Logistics {
    pub enabled: bool,
    pub trains: Vec<Train>,
    /// Per battalion: days of bread in the packs.
    pub bread: Vec<Fx>,
    /// Per battalion: shoe wear left, 1 new to 0 barefoot.
    pub shoes: Vec<Fx>,
    /// Per battalion: on a forced march.
    pub forced: Vec<bool>,
    /// Per battalion: men fallen out who may come back.
    pub fallen: Vec<u32>,
    /// Per battery: horses in the teams.
    pub teams: Vec<u32>,
    /// Per battalion: where it stood an hour ago (for wear).
    pub last_pos: Vec<V2>,
    /// Per battalion: plundering until this tick.
    pub plunder_until: Vec<u64>,
    /// Totals per side: men who fell out, came back, were swept up.
    pub fell_out: [u32; 2],
    pub came_back: [u32; 2],
    pub swept_up: [u32; 2],
    pub horses_lost: [u32; 2],
    pub trains_taken: [u32; 2],
}

impl Logistics {
    pub fn hash_into(&self, h: &mut StateHasher) {
        if !self.enabled {
            return;
        }
        for t in &self.trains {
            h.v2(t.pos);
            h.u64(t.bread as u64 | (t.shoes as u64) << 32);
            h.u64(t.cartridges as u64 | (t.followers as u64) << 40 | (t.taken as u64) << 41);
            if let Some((_, s)) = &t.route {
                h.fx(*s);
            }
        }
        for i in 0..self.bread.len() {
            h.fx(self.bread[i]);
            h.fx(self.shoes[i]);
            h.u64(self.fallen[i] as u64 | (self.forced[i] as u64) << 32 | (self.teams[i] as u64) << 33);
            h.u64(self.plunder_until[i]);
        }
    }
}

/// Is `x` within `m` metres of `y`?
fn near(x: V2, y: V2, m: i64) -> bool {
    (x.x - y.x).abs() < fxi(m) && (x.y - y.y).abs() < fxi(m) && x.dist(y) < fxi(m)
}

impl Sim {
    /// Turn on the army's tail: a train for each officer listed, at its
    /// officer, full; every battalion with a day's bread and sound shoes.
    pub fn enable_logistics(&mut self, officers: &[u32]) {
        self.logistics.enabled = true;
        for &o in officers {
            let off = &self.officers[o as usize];
            let (bread, cartridges) = Train::full_load(self.armies[off.side.idx()].rules.train_pct);
            self.logistics.trains.push(Train {
                side: off.side,
                officer: o,
                pos: off.pos,
                route: None,
                bread,
                cartridges,
                shoes: Train::FULL_SHOES,
                followers: true,
                taken: false,
            });
        }
        self.sync_logistics();
    }

    /// Size the per-battalion state (new regiments start fresh).
    pub(crate) fn sync_logistics(&mut self) {
        let l = &mut self.logistics;
        let n = self.bns.len();
        let from = l.bread.len();
        l.bread.resize(n, fxi(PACK_DAYS));
        l.shoes.resize(n, ONE);
        l.forced.resize(n, false);
        l.fallen.resize(n, 0);
        l.plunder_until.resize(n, 0);
        l.teams.resize(n, 0);
        l.last_pos.resize(n, V2::ZERO);
        for i in from..n {
            let b = &self.bns[i];
            l.last_pos[i] = b.pos;
            if b.kind == Arm::Artillery {
                l.teams[i] = b.slots.companies * HORSES_PER_GUN;
            }
        }
    }

    /// Pace factor for a battalion: forced marches, bare feet, gun teams.
    pub fn march_k(&self, i: usize) -> Fx {
        let l = &self.logistics;
        if !l.enabled || i >= l.bread.len() {
            return ONE;
        }
        let b = &self.bns[i];
        if b.kind == Arm::Artillery && l.teams[i] < b.slots.companies * HORSES_TO_MOVE {
            return ZERO; // no teams: the guns stand where they are
        }
        let mut k = ONE;
        if l.forced[i] {
            k *= fx(15, 10);
        }
        if l.shoes[i] < fx(15, 100) {
            k *= fx(85, 100);
        }
        if l.plunder_until[i] > self.tick {
            k = ZERO;
        }
        k
    }

    /// Is battalion `i` fed from a train of its side (and which)?
    pub(crate) fn train_near(&self, i: usize) -> Option<usize> {
        let b = &self.bns[i];
        self.logistics
            .trains
            .iter()
            .position(|t| !t.taken && t.side == b.side && t.bread > 0 && near(t.pos, b.pos, TRAIN_FEED_M))
    }

    /// Trains follow their corps along the road, a little behind it.
    pub(crate) fn train_step(&mut self) {
        if !self.logistics.enabled {
            return;
        }
        if self.logistics.bread.len() != self.bns.len() {
            self.sync_logistics();
        }
        let hourly = self.tick.is_multiple_of(crate::campaign::HOUR / 2);
        let dtk = self.dtk();
        for t in 0..self.logistics.trains.len() {
            let tr = &self.logistics.trains[t];
            if tr.taken {
                continue;
            }
            let goal = self.officers[tr.officer as usize].pos;
            // Every half hour, pick a road to the corps if it is far off
            // (and the road it is on does not already lead there).
            if hourly {
                let far = !near(tr.pos, goal, TRAIN_TRAIL_M * 2);
                let on_way = tr.route.as_ref().is_some_and(|(r, _)| {
                    r.path.last().is_some_and(|&e| near(e, goal, TRAIN_TRAIL_M))
                });
                if !far {
                    self.logistics.trains[t].route = None;
                } else if !on_way {
                    let route = self.roads.route(tr.pos, goal);
                    self.logistics.trains[t].route = route.map(|r| (r, ZERO));
                }
            }
            let tr = &mut self.logistics.trains[t];
            let step = tr.pace() * dtk;
            match tr.route.as_mut() {
                Some((r, s)) => {
                    *s = (*s + step).min(r.length());
                    tr.pos = r.at(*s).0;
                    if *s >= r.length() || near(tr.pos, goal, TRAIN_TRAIL_M) {
                        tr.route = None;
                    }
                }
                None if !near(tr.pos, goal, TRAIN_TRAIL_M) => tr.pos = tr.pos.approach(goal, step),
                None => {}
            }
        }
    }

    /// Hourly: wear, packs, stragglers, teams, trains taken and refilled.
    pub(crate) fn logistics_hour(&mut self) {
        if !self.logistics.enabled {
            return;
        }
        self.sync_logistics();
        self.trains_taken_step();
        let cond = self.weather.conditions();
        let feeds: Vec<(Side, V2)> = self
            .campaign
            .as_ref()
            .map(|c| c.towns.iter().filter(|t| t.raided == 0 && t.has(crate::campaign::Building::Depot)).filter_map(|t| t.owner.map(|s| (s, t.pos))).collect())
            .unwrap_or_default();
        // Trains at one of their own depots fill up.
        let loads = [self.armies[0].rules.train_pct, self.armies[1].rules.train_pct].map(Train::full_load);
        for t in &mut self.logistics.trains {
            if !t.taken && feeds.iter().any(|&(s, p)| s == t.side && near(p, t.pos, 1_000)) {
                (t.bread, t.cartridges) = loads[t.side.idx()];
                t.shoes = Train::FULL_SHOES;
            }
        }
        for i in 0..self.bns.len() {
            if self.bns[i].alive == 0 {
                continue;
            }
            let (side, kind, pos) = (self.bns[i].side, self.bns[i].kind, self.bns[i].pos);
            let s = side.idx();
            // Shoes wear with the road walked, faster in mud and forced.
            let moved = pos.dist(self.logistics.last_pos[i]);
            self.logistics.last_pos[i] = pos;
            let mut wear = moved / fxi(SHOE_KM * 1000);
            if cond.mud_pct > 30 {
                wear = wear * fx(15, 10);
            }
            if self.logistics.forced[i] {
                wear = wear * fx(15, 10);
            }
            if kind != Arm::Artillery {
                self.logistics.shoes[i] = (self.logistics.shoes[i] - wear).max(ZERO);
            }
            let marching = moved > fxi(500);
            // Men fall out: on a forced march, and barefoot on the road.
            let mut rate = ZERO;
            if marching && self.logistics.forced[i] {
                rate += fx(2, 100);
            }
            if marching && self.logistics.shoes[i] < fx(15, 100) {
                rate += fx(5, 1000);
            }
            if rate > ZERO {
                let n = (fxi(self.bns[i].alive as i64) * rate).to_num::<u32>();
                let gone = self.fall_out(i, n);
                self.logistics.fallen[i] += gone;
                self.logistics.fell_out[s] += gone;
                // The rest arrive tired.
                let b = &mut self.bns[i];
                b.cohesion = (b.cohesion - fx(3, 100)).max(fx(3, 10));
            }
            // A supply train in reach: new shoes, cartridges and full packs.
            if let Some(t) = self.train_near(i) {
                let men = self.bns[i].alive;
                let tr = &mut self.logistics.trains[t];
                if self.logistics.shoes[i] < fx(5, 10) && tr.shoes >= men && kind != Arm::Artillery {
                    tr.shoes -= men;
                    self.logistics.shoes[i] = ONE;
                }
            }
            // Gun teams: horses starve without forage and die.
            if kind == Arm::Artillery {
                let found = fx(self.world.forage_percent(pos), 100) * self.weather.forage_share();
                let fed = self.bns[i].supplied || found > fx(4, 10);
                let teams = self.logistics.teams[i];
                if !fed && teams > 0 {
                    let die = ((fxi(teams as i64) * (ONE - found) * fx(1, 100)).to_num::<u32>()).max(1).min(teams);
                    self.logistics.teams[i] -= die;
                    self.logistics.horses_lost[s] += die;
                } else if fed && feeds.iter().any(|&(fs, p)| fs == side && near(p, pos, 1_000)) {
                    // Remounts at the depot.
                    let full = self.bns[i].slots.companies * HORSES_PER_GUN;
                    self.logistics.teams[i] = (teams + 2).min(full);
                }
            }
            // Stragglers come back to their colours: fed, and out of reach
            // of the enemy. Enemy horse about sweeps them up instead.
            let fallen = self.logistics.fallen[i];
            if fallen > 0 {
                let b = &self.bns[i];
                let horse_near = self.bns.iter().any(|e| e.side != side && e.alive > 0 && e.kind == Arm::Cavalry && e.morale != Morale::Routing && near(e.pos, b.pos, 3_000));
                if horse_near {
                    let n = (fallen / 10).max(1);
                    self.logistics.fallen[i] -= n;
                    self.logistics.swept_up[s] += n;
                } else if b.morale != Morale::Routing
                    && b.hunger < fx(1, 2)
                    && !self.enemy_near(i, fxi(crate::march::RESOLVE_M))
                {
                    let n = (fallen / 12).max(1);
                    let back = self.fall_in(i, n);
                    self.logistics.fallen[i] -= back.min(fallen);
                    self.logistics.came_back[s] += back;
                }
            }
        }
    }

    /// Bread: a battalion out of supply eats from its packs (an hour's
    /// bread) and is fed if they hold any. Called by the hourly supply.
    pub(crate) fn eat_from_packs(&mut self, i: usize) -> bool {
        if !self.logistics.enabled || i >= self.logistics.bread.len() {
            return false;
        }
        let hour = ONE / fxi(24);
        if self.logistics.bread[i] >= hour {
            self.logistics.bread[i] -= hour;
            true
        } else {
            false
        }
    }

    /// Bread: a battalion in supply tops its packs up to a day.
    pub(crate) fn fill_packs(&mut self, i: usize) {
        if self.logistics.enabled && i < self.logistics.bread.len() {
            self.logistics.bread[i] = self.logistics.bread[i].max(fxi(PACK_DAYS));
        }
    }

    /// Fed from a train: draw the bread from its wagons.
    pub(crate) fn draw_from_train(&mut self, i: usize) -> bool {
        if !self.logistics.enabled {
            return false;
        }
        let Some(t) = self.train_near(i) else { return false };
        let need = self.bns[i].alive.div_ceil(24);
        let tr = &mut self.logistics.trains[t];
        tr.bread = tr.bread.saturating_sub(need);
        true
    }

    /// Does battalion `i` draw on a train that has its followers along?
    pub(crate) fn has_followers(&self, i: usize) -> bool {
        self.logistics.enabled && self.train_near(i).is_some_and(|t| self.logistics.trains[t].followers)
    }

    /// Up to `n` men of battalion `i` fall out; returns how many did.
    fn fall_out(&mut self, i: usize, n: u32) -> u32 {
        let (first, men) = (self.bns[i].first as usize, self.bns[i].men as usize);
        let mut gone = 0;
        for k in (first..first + men).rev() {
            if gone == n {
                break;
            }
            if self.soldiers.state[k] == SoldierState::Ok {
                self.soldiers.state[k] = SoldierState::Gone;
                gone += 1;
            }
        }
        self.bns[i].alive -= gone;
        gone
    }

    /// Up to `n` fallen-out men of battalion `i` rejoin; returns how many.
    fn fall_in(&mut self, i: usize, n: u32) -> u32 {
        let (first, men, pos) = (self.bns[i].first as usize, self.bns[i].men as usize, self.bns[i].pos);
        let mut back = 0;
        for k in first..first + men {
            if back == n {
                break;
            }
            if self.soldiers.state[k] == SoldierState::Gone {
                self.soldiers.state[k] = SoldierState::Ok;
                self.soldiers.pos[k] = pos;
                back += 1;
            }
        }
        self.bns[i].alive += back;
        back
    }

    /// The baggage temptation: an enemy at an unguarded train takes it, and
    /// the battalions about it fall to plunder for two hours, unless one of
    /// their officers is with them or they are veterans.
    fn trains_taken_step(&mut self) {
        for t in 0..self.logistics.trains.len() {
            let tr = &self.logistics.trains[t];
            if tr.taken {
                continue;
            }
            let (side, pos) = (tr.side, tr.pos);
            let live = |b: &&crate::Battalion| b.alive > 0 && b.morale != Morale::Routing;
            let guarded = self.bns.iter().filter(live).any(|b| b.side == side && near(b.pos, pos, GUARD_M));
            let taker = self.bns.iter().filter(live).any(|b| b.side != side && near(b.pos, pos, TAKE_M));
            if guarded || !taker {
                continue;
            }
            self.logistics.trains[t].taken = true;
            self.logistics.trains_taken[1 - side.idx()] += 1;
            for i in 0..self.bns.len() {
                let b = &self.bns[i];
                if b.side == side || b.alive == 0 || !near(b.pos, pos, PLUNDER_M) {
                    continue;
                }
                let officer = self.officers.iter().any(|o| o.side == b.side && near(o.pos, b.pos, 300));
                if officer || b.quality >= fx(9, 10) {
                    continue;
                }
                self.logistics.plunder_until[i] = self.tick + 2 * crate::campaign::HOUR;
                let b = &mut self.bns[i];
                b.cohesion = fx(3, 10);
                b.dest = None;
            }
        }
    }

    /// Issue four days' bread to a battalion in supply (see `Command::IssueBread`).
    pub(crate) fn issue_bread(&mut self, bn: u32) {
        let i = bn as usize;
        self.sync_logistics();
        self.logistics.bread[i] = fxi(ISSUED_DAYS);
        let men = self.bns[i].alive;
        if let Some(t) = self.train_near(i) {
            let tr = &mut self.logistics.trains[t];
            tr.bread = tr.bread.saturating_sub(men * ISSUED_DAYS as u32);
        }
    }

    /// Can battalion `bn` be issued bread here: in supply, or by a train?
    pub(crate) fn can_issue_bread(&self, bn: u32) -> bool {
        let i = bn as usize;
        self.logistics.enabled && (self.bns[i].supplied || self.train_near(i).is_some())
    }
}
