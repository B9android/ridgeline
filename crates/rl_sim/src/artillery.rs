//! M2: guns. Round shot is a ball traced over the shared heightfield: it flies
//! a flat arc to its first graze, then ricochets in falling hops on hard
//! ground or buries itself in soft ground. It strikes every man whose body
//! its path passes through, until its energy is spent, so a ball down the axis
//! of a column or into a square kills men in rank after rank. Canister is a
//! cone of musket-sized balls, deadly close in.
//!
//! A battery is a unit of `Arm::Artillery`: each company is one gun and its
//! crew; the first man of each company is the gun captain, who carries the
//! gun's reload clock and ammunition.

use crate::{SoldierState, Sim, TICKS_PER_SEC};
use rl_core::{Fx, ONE, V2, ZERO, fx, fxi};
use rl_world::Ground;

/// Round shot reaches about 1,000 m (REDESIGN 2.1).
pub const ROUND_SHOT_RANGE: i64 = 1000;
/// Canister is used inside 350 m.
pub const CANISTER_RANGE: i64 = 350;
/// Rounds in a gun's limber and caisson.
pub const GUN_ROUNDS: u16 = 120;
const ROUND_SHOT_RELOAD_S: i64 = 30;
const CANISTER_RELOAD_S: i64 = 24;
const CANISTER_BALLS: u32 = 41;
/// Muzzle velocity of a 6-pounder, m/s, for the arc to first graze.
const MUZZLE_V: i64 = 450;

fn gauss(r: &mut rl_core::Rng) -> Fx {
    r.signed() + r.signed() + r.signed()
}

/// Unit vector from a gun toward its target, for placing the muzzle cloud.
fn aim_dir_hint(from: V2, to: V2) -> V2 {
    (to - from).norm()
}


impl Sim {
    /// terrain: soft ground (or any unmetalled ground in deep mud or snow)
    /// swallows a ball at its first graze.
    fn soft_at(&self, p: V2) -> bool {
        self.world.soft_ground(p)
            || (self.weather.deep_mud() && !matches!(self.world.ground_at(p), Ground::Rock | Ground::Town | Ground::Road | Ground::Bridge | Ground::Fort))
    }

    /// Every loaded gun of battery `i` fires at battalion `t`.
    pub(crate) fn gun_fire(&mut self, i: usize, t: usize, downed: &mut Vec<u32>) {
        let b = &self.bns[i];
        let reload_pct = self.armies[b.side.idx()].rules.gun_reload_pct;
        let (first, per, guns) = (b.first as usize, b.slots.per_company as usize, b.slots.companies as usize);
        let tgt = &self.bns[t];
        let (tfirst, tmen, tpos) = (tgt.first as usize, tgt.men as usize, tgt.pos);
        let range = b.pos.dist(tpos);
        let canister = range < fxi(CANISTER_RANGE);
        let mut fired = 0u32;
        let mut scare = 0u32;
        for g in 0..guns {
            let captain = first + g * per;
            let crew = (captain..captain + per).filter(|&k| self.soldiers.state[k] == SoldierState::Ok).count();
            if crew < 3 || self.soldiers.ammo[captain] == 0 {
                continue;
            }
            if self.soldiers.reload[captain] > 0 {
                self.soldiers.reload[captain] -= 1;
                continue;
            }
            // A short-handed gun is slower to serve.
            let base = if canister { CANISTER_RELOAD_S } else { ROUND_SHOT_RELOAD_S };
            let secs = base * per as i64 / crew as i64 * reload_pct / 100;
            self.soldiers.reload[captain] = (secs * TICKS_PER_SEC + self.fire_rng.below(20) as i64) as u16;
            self.soldiers.ammo[captain] -= 1;
            self.soldiers.fired[captain] = self.tick;
            fired += 1;
            let muzzle = self.soldiers.pos[captain];
            self.smoke.emit(muzzle + (aim_dir_hint(muzzle, tpos)).scale(fxi(6)), crate::smoke::GUN_PUFF);
            let aim = self.soldiers.pos[tfirst + self.fire_rng.below(tmen as u64) as usize];
            if canister {
                let (hw, hh) = self.bns[t].kind.body();
                let base_dir = (aim - muzzle).norm();
                let balls = CANISTER_BALLS * self.armies[self.bns[i].side.idx()].rules.canister_pct as u32 / 100;
                for _ in 0..balls {
                    let dir = (base_dir + base_dir.perp().scale(gauss(&mut self.fire_rng) * fx(45, 1000))).norm();
                    let rise = gauss(&mut self.fire_rng) * fx(25, 1000);
                    self.shots[self.bns[i].side.idx()] += 1;
                    if let Some(j) = self.ray_hit(muzzle, dir, rise, tfirst..tfirst + tmen, hw, hh)
                        && self.soldiers.pos[j].dist(muzzle) < fxi(CANISTER_RANGE + 50) {
                            downed.push(j as u32);
                        }
                }
                scare += balls;
                self.impact(crate::ImpactKind::Canister, muzzle, aim);
            } else {
                self.shots[self.bns[i].side.idx()] += 1;
                self.round_shot(i, muzzle, aim, downed);
                // A ball tearing through the ranks frightens far beyond its victims.
                scare += 12;
            }
        }
        if fired > 0 {
            let b = &mut self.bns[i];
            b.volley_tick = self.tick;
        }
        self.bns[t].shots_in += scare;
    }

    /// Trace one round shot from `muzzle` toward `aim`, and strike the enemy
    /// men its path passes through.
    fn round_shot(&mut self, gun_bn: usize, muzzle: V2, aim: V2, downed: &mut Vec<u32>) {
        let side = self.bns[gun_bn].side;
        let to = aim - muzzle;
        let range = to.len();
        // Gunners lay to graze just short of the target and let it bounce on.
        let dir = (to.norm() + to.norm().perp().scale(gauss(&mut self.fire_rng) * fx(6, 1000))).norm();
        let graze = (range - fxi(30) + range * gauss(&mut self.fire_rng) * fx(5, 100)).max(fxi(40));
        let z0 = self.world.height_at(muzzle) + ONE;
        let (path, grazes) = self.ball_flight(muzzle, dir, z0, graze);
        for (n, &g) in grazes.iter().enumerate() {
            let kind = if n == 0 { crate::ImpactKind::Graze } else { crate::ImpactKind::Bounce };
            self.impact(kind, muzzle, muzzle + dir.scale(fxi(g)));
        }
        let len = fxi(path.len() as i64);
        let perp = dir.perp();
        // Every enemy whose body the ball's path passes through, nearest first.
        let mut struck: Vec<(Fx, usize)> = Vec::new();
        for j in 0..self.soldiers.len() {
            if self.soldiers.state[j] != SoldierState::Ok {
                continue;
            }
            let o = &self.bns[self.soldiers.bn[j] as usize];
            if o.side == side {
                continue;
            }
            let rel = self.soldiers.pos[j] - muzzle;
            let along = rel.dot(dir);
            if along < fxi(2) || along >= len {
                continue;
            }
            let (hw, hh) = o.kind.body();
            if rel.dot(perp).abs() > hw + fx(5, 100) {
                continue;
            }
            let z = path[along.to_num::<usize>()];
            let above = z - self.world.height_at(self.soldiers.pos[j]);
            if above >= ZERO && above <= hh * fxi(2) {
                struck.push((along, j));
            }
        }
        struck.sort_unstable();
        // Each man struck takes energy from the ball: it stops after about eight.
        for (_, j) in struck.into_iter().take(8) {
            downed.push(j as u32);
            let at = self.soldiers.pos[j];
            self.impact(crate::ImpactKind::Hit, muzzle, at);
        }
    }

    /// Absolute ball height at each metre along `dir` from `from`: a flat arc
    /// to the first graze, then ricochet hops on hard ground, or burial in soft.
    pub fn ball_path(&self, from: V2, dir: V2, z0: Fx, graze: Fx) -> Vec<Fx> {
        self.ball_flight(from, dir, z0, graze).0
    }

    /// [`Sim::ball_path`], with the distances (metres) where the ball struck
    /// the ground: its first graze, then each ricochet.
    pub fn ball_flight(&self, from: V2, dir: V2, z0: Fx, graze: Fx) -> (Vec<Fx>, Vec<i64>) {
        let mut grazes = Vec::new();
        let max = ROUND_SHOT_RANGE as usize + 300;
        let mut out = Vec::with_capacity(max);
        let g = graze.to_num::<i64>().max(1);
        let zg = self.world.height_at(from + dir.scale(graze));
        // Arc apex for a flat trajectory: g * L^2 / (8 v^2).
        let apex = fxi(g * g) * fx(98, 10) / fxi(8 * MUZZLE_V * MUZZLE_V);
        let mut d = 0i64;
        while d < g {
            let t = fx(d, g);
            let z = z0 + (zg - z0) * t + apex * fxi(4) * t * (ONE - t);
            let ground = self.world.height_at(from + dir.scale(fxi(d)));
            if z <= ground {
                break; // a crest in the way: early graze
            }
            out.push(z);
            d += 1;
        }
        grazes.push(d);
        // Ricochets: hops of falling length and height while the ground is hard.
        let mut hop = (fxi(d) / fxi(2)).clamp(fxi(40), fxi(220));
        loop {
            let p = from + dir.scale(fxi(d));
            if self.soft_at(p) || hop < fxi(12) || d as usize >= max {
                break;
            }
            let l = hop.to_num::<i64>();
            let h = (hop / fxi(60)).min(fx(25, 10));
            for s in 0..l {
                let t = fx(s, l);
                let ground = self.world.height_at(from + dir.scale(fxi(d + s)));
                out.push(ground + h * fxi(4) * t * (ONE - t));
            }
            d += l;
            grazes.push(d);
            hop *= fx(6, 10);
        }
        // The spent ball rolls a little way, low enough to break legs.
        if !self.soft_at(from + dir.scale(fxi(d))) {
            for s in 0..30 {
                out.push(self.world.height_at(from + dir.scale(fxi(d + s))) + fx(2, 10));
            }
        }
        out.truncate(max);
        grazes.retain(|&g| (g as usize) < max);
        (out, grazes)
    }
}

/// Slot geometry for a battery: guns 15 m apart, crews of `per` around them.
pub fn battery_slots(guns: u32, per: u32) -> crate::SlotParams {
    crate::SlotParams { ranks: 2, companies: guns, per_company: per, file_w: fx(15, 10), rank_d: fxi(3), co_gap: fxi(9) }
}

/// Slot geometry for cavalry: two ranks, a metre a file, squadrons 4 m apart.
pub fn cavalry_slots(squadrons: u32, per: u32) -> crate::SlotParams {
    crate::SlotParams { ranks: 2, companies: squadrons, per_company: per, file_w: ONE, rank_d: fxi(3), co_gap: fxi(4) }
}
