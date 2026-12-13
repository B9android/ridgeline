//! M1: musketry and morale.
//!
//! Fire is geometry: each man who can level his musket (front two ranks, see
//! [`SlotParams::can_fire`]) reloads on his own clock and fires a ball along
//! a dispersed ray. The ray is tested against the target's real soldier
//! positions; the first man it passes within a body's width of, at a height
//! the ball can reach, is down. Most balls miss. Every ball adds suppression.
//!
//! Morale is the main state: casualties and suppression drain **resolve**;
//! resolve sets the morale state (steady, shaken, wavering, routing) with
//! hysteresis. A unit breaks long before it is destroyed.

use crate::{Arm, Battalion, Formation, SoldierState, Side, Sim, TICKS_PER_SEC, dt};
use rl_core::{Fx, ONE, Rng, V2, ZERO, fx, fxi};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum Morale {
    Steady,
    Shaken,
    Wavering,
    Routing,
}

impl Morale {
    pub fn name(self) -> &'static str {
        match self {
            Morale::Steady => "steady",
            Morale::Shaken => "shaken",
            Morale::Wavering => "wavering",
            Morale::Routing => "routing",
        }
    }

    /// Next state for a resolve value, with hysteresis so units don't flicker.
    fn next(self, r: Fx, enemy_near: bool) -> Morale {
        use Morale::*;
        let (to_shaken, from_shaken) = (fx(55, 100), fx(65, 100));
        let (to_wavering, from_wavering) = (fx(30, 100), fx(38, 100));
        let to_rout = fx(12, 100);
        match self {
            Steady if r < to_shaken => Shaken.next(r, enemy_near),
            Shaken if r < to_wavering => Wavering.next(r, enemy_near),
            Shaken if r > from_shaken => Steady,
            Wavering if r < to_rout => Routing,
            Wavering if r > from_wavering => Shaken,
            // A rout only ends away from the enemy, once resolve returns.
            Routing if r > from_wavering && !enemy_near => Wavering,
            s => s,
        }
    }

    /// Multiplier on musket dispersion from fear.
    fn dispersion(self) -> Fx {
        match self {
            Morale::Steady => ONE,
            Morale::Shaken => fx(125, 100),
            Morale::Wavering => fx(160, 100),
            Morale::Routing => fxi(3),
        }
    }
}

/// Approximately normal, mean 0, sigma 1 (sum of three uniforms).
const ARM_SHIFT: u32 = 30;
const MAN_MASK: u32 = (1 << 29) - 1;
/// M7: set on a man struck by his own side's fire (a friend taken for the enemy).
const FRIENDLY: u32 = 1 << 29;

fn gauss(r: &mut Rng) -> Fx {
    r.signed() + r.signed() + r.signed()
}

/// How formation changes the stress a unit feels. Depth reassures: men in a
/// column feel the press of comrades behind them.
pub fn formation_stress(f: Formation) -> Fx {
    match f {
        Formation::Line => ONE,
        Formation::Column => fx(COLUMN_STRESS_PCT, 100),
        Formation::Square => fx(85, 100),
    }
}

/// Resolve lost per second, per unit of attacker weight, while a formed enemy
/// advances on you inside 150 m. Calibrated with `rl_cli duel --assault`.
const THREAT_PER_MILLE: i64 = 5;

const COLUMN_STRESS_PCT: i64 = 70;

/// Weight a formation brings to a charge.
fn shock_mass(f: Formation, kind: crate::Arm) -> Fx {
    match (kind, f) {
        (crate::Arm::Cavalry, _) => fx(16, 10),
        (_, Formation::Column) => fx(13, 10),
        (_, Formation::Line) => fx(8, 10),
        (_, Formation::Square) => fx(2, 10),
    }
}



impl Sim {
    /// Line of sight between two points at standing eye height, against the
    /// shared heightfield (reverse slopes hide men).
    pub fn line_of_sight(&self, a: V2, b: V2) -> bool {
        let eye = fx(15, 10);
        let ha = self.world.height_at(a) + eye;
        let hb = self.world.height_at(b) + eye;
        for i in 1..8 {
            let t = fx(i, 8);
            let p = a + (b - a).scale(t);
            if self.world.height_at(p) > ha + (hb - ha) * t + fx(5, 10) {
                return false;
            }
        }
        // terrain: woods and buildings hide men too.
        !self.world.sight_blocked(a, b, eye)
    }

    /// First standing man of `range` along a flat ray from `from`, within half
    /// a body's width, at a height the ball (rising `rise` per metre) can reach.
    pub(crate) fn ray_hit(&self, from: V2, dir: V2, rise: Fx, range: std::ops::Range<usize>, half_w: Fx, half_h: Fx) -> Option<usize> {
        let side = dir.perp();
        let mut hit: Option<(Fx, usize)> = None;
        for j in range {
            if self.soldiers.state[j] != SoldierState::Ok {
                continue;
            }
            let rel = self.soldiers.pos[j] - from;
            let along = rel.dot(dir);
            if along < ONE || hit.is_some_and(|(h, _)| along >= h) {
                continue;
            }
            if rel.dot(side).abs() < half_w && (rise * along).abs() < half_h {
                hit = Some((along, j));
            }
        }
        hit.map(|(_, j)| j)
    }

    /// How sheltered a battalion is: the mean cover of works its men stand
    /// behind (each man counts the best work within 25 m of him).
    pub fn shelter(&self, i: usize) -> Fx {
        let b = &self.bns[i];
        let works: Vec<(V2, Fx)> = self
            .works
            .iter()
            .filter(|w| w.side == b.side && w.pos.dist(b.pos) < b.slots.line_frontage() + fxi(40))
            .map(|w| (w.pos, w.cover()))
            .collect();
        if b.alive == 0 {
            return ZERO;
        }
        let (first, men) = (b.first as usize, b.men as usize);
        let mut sum = ZERO;
        for k in (first..first + men).step_by(4) {
            if self.soldiers.state[k] != SoldierState::Ok {
                continue;
            }
            let p = self.soldiers.pos[k];
            let dug = works.iter().filter(|(w, _)| w.dist(p) < fxi(25)).map(|&(_, c)| c).max().unwrap_or(ZERO);
            // terrain: walls, houses, parapets and trees shelter men as earth does.
            let ground = fx(self.world.cover_percent(p), 100);
            sum += dug.max(ground);
        }
        sum / fxi(b.alive.div_ceil(4).max(1) as i64)
    }

    fn enemy_within(&self, b: &Battalion, d: Fx) -> bool {
        self.bns.iter().any(|o| o.side != b.side && o.alive > 0 && o.morale != Morale::Routing && o.pos.dist(b.pos) < d)
    }

    /// Choose targets, then let every loaded, eligible man fire.
/// (Struck men are collected as soldier index | shooter arm << ARM_SHIFT.)
    /// M11: does this battalion have a skirmish screen out? Foot of an army
    /// with the screen, not in square.
    pub fn screens(&self, b: &Battalion) -> bool {
        b.kind == Arm::Infantry && b.formation != Formation::Square && self.rules(b.side).has(rl_rules::Unlock::SkirmishScreen)
    }

    /// How far a side's skirmishers reach: a quarter further than the musket,
    /// or the rifle's reach if that is further.
    pub fn screen_range(&self, side: Side) -> Fx {
        let r = self.rules(side);
        let reach = r.musket_range * fx(rl_rules::SCREEN_REACH_PCT, 100);
        if r.has(rl_rules::Unlock::Riflemen) { reach.max(fxi(rl_rules::RIFLE_RANGE_M)) } else { reach }
    }

    /// Men in a battalion's screen: its light company (a sixth), or more in
    /// open order.
    pub fn screen_men(&self, i: usize) -> usize {
        let b = &self.bns[i];
        if !self.screens(b) {
            return 0;
        }
        (b.men as i64 * self.rules(b.side).screen_pct / 600) as usize
    }

    pub(crate) fn fire_step(&mut self) {
        let n = self.bns.len();
        // Old impacts fade (the renderer has long drawn them).
        let old = self.tick.saturating_sub(crate::IMPACT_TTL);
        self.impacts.retain(|m| m.tick >= old);
        for i in 0..n {
            let b = &self.bns[i];
            let ready = b.alive > 0
                && !b.aggregated
                && b.kind != Arm::Cavalry
                && b.morale != Morale::Routing
                && b.changing.is_none()
                && b.dest.is_none();
            let range = match b.kind {
                Arm::Artillery => fxi(crate::artillery::ROUND_SHOT_RANGE),
                // M11: a skirmish screen opens the fight further out.
                _ if self.screens(b) => self.screen_range(b.side),
                _ => self.rules(b.side).musket_range,
            };
            // terrain: rain, snow and fog hide targets beyond what a man can see.
            let range = range.min(fxi(crate::command::SIGHT_M) * self.weather.visibility());
            let mut best: Option<(Fx, u32)> = None;
            if ready {
                for o in &self.bns {
                    if o.side == b.side || o.alive == 0 || o.aggregated {
                        continue;
                    }
                    let to = o.pos - b.pos;
                    let d = to.len();
                    if d > range || (b.formation != Formation::Square && to.norm().dot(b.facing) < fx(5, 10)) {
                        continue;
                    }
                    if best.is_none_or(|(bd, _)| d < bd) && self.line_of_sight(b.pos, o.pos) {
                        best = Some((d, o.id));
                    }
                }
            }
            self.bns[i].target = best.map(|(_, id)| id);
        }
        // M7: a friend in the smoke, in a coat like the enemy's.
        self.mistake_targets();

        // Every battalion fires at the state as it stood at the start of the
        // tick; hits land afterwards, so no side gains by being first in the list.
        let mut downed: Vec<u32> = Vec::new();
        for i in 0..n {
            let Some(t) = self.bns[i].target else {
                self.reload_idle(i);
                continue;
            };
            let t = t as usize;
            if self.bns[i].kind == Arm::Artillery {
                let before = downed.len();
                self.gun_fire(i, t, &mut downed);
                // Mark the gunners' work: the top bits carry the shooter's arm.
                let friendly = if self.bns[t].side == self.bns[i].side { FRIENDLY } else { 0 };
                for d in &mut downed[before..] {
                    *d |= (Arm::Artillery as u32) << ARM_SHIFT | friendly;
                }
                continue;
            }
            // Fire control: who the officers let fire this tick. Beyond musket
            // range the skirmishers fire at will whatever the battalion's mode.
            let long = self.bns[i].pos.dist(self.bns[t].pos) > self.rules(self.bns[i].side).musket_range;
            let mode = if long { crate::FireMode::AtWill } else { self.bns[i].fire.mode };
            let order = if long { Some(None) } else { self.fire_control(i) };
            let b = &self.bns[i];
            let rules = &self.armies[b.side.idx()].rules;
            // M11: improved powder makes less smoke.
            let puff = (crate::smoke::MUSKET_PUFF as i64 * rules.smoke_pct / 100) as u32;
            let reload_ticks = (rules.reload_s * fxi(TICKS_PER_SEC)).to_num::<i64>().max(4);
            let reload_ticks = if b.morale >= Morale::Wavering { reload_ticks * 3 / 2 } else { reload_ticks };
            // terrain: wet priming in rain and snow.
            let misfire = (fx(rules.misfire_pct, 100) + self.weather.misfire_add()).min(ONE);
            // Smoke between firer and target (his own included) spoils the aim.
            let fear = b.morale.dispersion() * (ONE + self.smoke.obscuration(b.pos, self.bns[t].pos));
            let fear = fear * fx(mode.aim_pct(), 100);
            let sv = fx(rules.musket_sigma_v_mrad, 1000) * fear;
            let sh = fx(rules.musket_sigma_h_mrad, 1000) * fear;
            let (first, men, formation, facing, slots) = (b.first as usize, b.men as usize, b.formation, b.facing, b.slots);
            // M11: beyond musket range only the skirmishers fire, aimed and
            // from out in front of the line; rifles reach further, load slower.
            let screen_n = if long { self.screen_men(i) } else { 0 };
            let rifles = long && rules.has(rl_rules::Unlock::Riflemen);
            let (sv, sh, reload_ticks) = if long {
                let aim = if rifles { fx(rl_rules::RIFLE_SIGMA_PCT, 200) } else { fx(1, 2) };
                let reload = if rifles { reload_ticks * rl_rules::RIFLE_RELOAD_PCT / 100 } else { reload_ticks };
                (sv * aim, sh * aim, reload)
            } else {
                (sv, sh, reload_ticks)
            };
            // Works of the target's side near it, for cover.
            let tgt = &self.bns[t];
            let cover: Vec<(V2, V2, Fx)> = self
                .works
                .iter()
                .filter(|w| w.side == tgt.side && w.pos.dist(tgt.pos) < fxi(120) && w.cover() > ZERO)
                .map(|w| (w.pos, w.facing, w.cover()))
                .collect();
            let (tfirst, tmen) = (tgt.first as usize, tgt.men as usize);
            let (half_w, half_h) = tgt.kind.body();
            let mut fired = 0u32;
            let mut shots_at = 0u32;
            let shooters = if long { first..first + screen_n.min(men) } else { first..first + men };
            for k in shooters {
                if self.soldiers.state[k] != SoldierState::Ok || self.soldiers.ammo[k] == 0 {
                    continue;
                }
                let slot = self.soldiers.slot[k];
                if !long && !slots.can_fire(formation, slot) {
                    continue;
                }
                if self.soldiers.reload[k] > 0 {
                    self.soldiers.reload[k] -= 1;
                    continue;
                }
                // Loaded: he fires when his officers let him.
                match order {
                    None => continue,
                    Some(Some(r)) if self.rank_of(k) != r => continue,
                    _ => {}
                }
                let me = self.soldiers.pos[k];
                // Aim at a man of the target; squares fire only off their own face.
                let aim_k = tfirst + self.fire_rng.below(tmen as u64) as usize;
                let aim = self.soldiers.pos[aim_k];
                let to = aim - me;
                if formation == Formation::Square && !long {
                    let (r, f) = slots.slot_facing(formation, slot);
                    if to.norm().dot(V2::local_to_world(facing, r, f)) < fx(5, 10) {
                        continue;
                    }
                }
                let jitter = (self.fire_rng.below(9) as u16) * TICKS_PER_SEC as u16;
                self.soldiers.reload[k] = reload_ticks as u16 + jitter;
                self.soldiers.ammo[k] -= 1;
                self.soldiers.fired[k] = self.tick;
                self.smoke.emit(me, puff);
                fired += 1;
                if self.fire_rng.chance(misfire) {
                    continue;
                }
                shots_at += 1;
                self.shots[self.bns[i].side.idx()] += 1;
                let dir = (to.norm() + to.norm().perp().scale(gauss(&mut self.fire_rng) * sh)).norm();
                let rise = gauss(&mut self.fire_rng) * sv;
                let Some(j) = self.ray_hit(me, dir, rise, tfirst..tfirst + tmen, half_w, half_h) else {
                    // A sample of the misses kicks up the ground about the target.
                    if (k as u64 + self.tick).is_multiple_of(5) {
                        let off = fxi(((k as i64 * 7919 + self.tick as i64) % 18) - 5);
                        let at = me + dir.scale(to.len() + off);
                        self.impact(crate::ImpactKind::Ball, me, at);
                    }
                    continue;
                };
                // Earthworks in front of the man stop the ball with their cover.
                let pj = self.soldiers.pos[j];
                let covered = cover.iter().any(|&(wp, wf, c)| {
                    pj.dist(wp) < fxi(25) && dir.dot(wf) < ZERO && self.fire_rng.chance(c)
                });
                if covered {
                    self.impact(crate::ImpactKind::Ball, me, pj);
                    continue;
                }
                // terrain: walls, timbers and tree trunks stop balls too.
                let stop = fx(self.world.cover_percent(pj) * 6, 1000);
                if stop > ZERO && self.fire_rng.chance(stop) {
                    self.impact(crate::ImpactKind::Ball, me, pj);
                    continue;
                }
                if long && self.bns[t].side != self.bns[i].side {
                    self.tally.screen_hits[self.bns[i].side.idx()] += 1;
                }
                downed.push(j as u32 | if self.bns[t].side == self.bns[i].side { FRIENDLY } else { 0 });
                self.impact(crate::ImpactKind::Hit, me, pj);
            }
            let b = &mut self.bns[i];
            if fired > 0 {
                b.volley_tick = self.tick;
            }
            let tb = &mut self.bns[t];
            tb.shots_in += shots_at * mode.shock_pct() / 100;
        }
        // A man can be struck by two balls in one tick; he falls once.
        downed.sort_unstable_by_key(|d| d & MAN_MASK);
        downed.dedup_by_key(|d| *d & MAN_MASK);
        for d in downed {
            let j = (d & MAN_MASK) as usize;
            let arm = (d >> ARM_SHIFT) as usize;
            // The training ground: a straw man is struck, and stays up.
            if let Some(t) = self.training.as_mut()
                && t.dummies.contains(&self.soldiers.bn[j])
            {
                t.dummy_hits += 1;
                self.hits[self.bns[self.soldiers.bn[j] as usize].side.foe().idx()] += 1;
                continue;
            }
            self.soldiers.state[j] = SoldierState::Down;
            let b = &mut self.bns[self.soldiers.bn[j] as usize];
            b.alive -= 1;
            if d & FRIENDLY != 0 {
                b.hits_in += 1;
                self.custom.friendly_hits[b.side.idx()] += 1;
                continue;
            }
            let shooter = b.side.foe();
            self.hits[shooter.idx()] += 1;
            self.tally.kills[shooter.idx()][arm] += 1;
            b.hits_in += 1;
        }
    }

    /// Turn this tick's fire into suppression, cohesion and resolve, then
    /// morale state and what that state makes the unit do.
    pub(crate) fn morale_step(&mut self) {
        let secs = dt();
        let n = self.bns.len();
        // Formed enemies coming on: the moral weight of an advancing column.
        let advancing: Vec<(Side, V2, V2, Fx)> = self
            .bns
            .iter()
            .filter(|b| b.dest.is_some() && b.morale < Morale::Wavering && b.alive > 0)
            .map(|b| (b.side, b.pos, b.facing, shock_mass(b.formation, b.kind) * b.kind.charge_speed()))
            .collect();
        let routing: Vec<(Side, V2)> =
            self.bns.iter().filter(|b| b.morale == Morale::Routing && b.alive > 0).map(|b| (b.side, b.pos)).collect();
        for i in 0..n {
            // Training dummies feel nothing.
            if self.is_dummy(i) {
                let b = &mut self.bns[i];
                (b.shots_in, b.hits_in) = (0, 0);
                continue;
            }
            let enemy_near = self.enemy_within(&self.bns[i], fxi(250));
            let nearest_enemy = self
                .bns
                .iter()
                .filter(|o| o.side != self.bns[i].side && o.alive > 0)
                .map(|o| o.pos)
                .min_by_key(|p| p.dist(self.bns[i].pos));
            let stress_pct = self.armies[self.bns[i].side.idx()].rules.stress_pct;
            // Shelter changes slowly: re-measure it every four seconds.
            if self.tick.is_multiple_of(16) {
                self.bns[i].shelter = self.shelter(i);
            }
            let shelter = self.bns[i].shelter;
            let (stress_k, rally_k) = (self.custom.stress(i), self.custom.rally(i));
            // Slice 1: a fit general close by steadies the men.
            let presence = self.in_presence(self.bns[i].side, self.bns[i].pos);
            let (stress_k, rally_k) = if presence { (stress_k * fx(85, 100), rally_k * fx(3, 2)) } else { (stress_k, rally_k) };
            let b = &mut self.bns[i];
            let alive = fxi(b.alive.max(1) as i64);
            // Men behind earthworks feel the fire less: a trench is a comfort.
            let k = formation_stress(b.formation) * fx(stress_pct, 100) / b.quality * (ONE - shelter * fx(6, 10)) * stress_k;
            b.suppression += fxi(b.shots_in as i64) * fxi(6) / alive;
            b.suppression -= b.suppression * fx(25, 100) * secs;
            let hits = fxi(b.hits_in as i64);
            let men0 = fxi(b.men as i64);
            let friends_running = routing.iter().filter(|(s, p)| *s == b.side && p.dist(b.pos) < fxi(300) && *p != b.pos).count();
            let mut d_r = -(hits * fx(22, 10) / men0 + b.suppression * fx(6, 1000) * secs) * k;
            d_r -= fxi(friends_running as i64) * fx(1, 1000) * secs * k;
            for &(s, p, f, weight) in &advancing {
                let to = b.pos - p;
                if s != b.side && to.len() < fxi(150) && to.norm().dot(f) > fx(8, 10) {
                    d_r -= weight * fx(THREAT_PER_MILLE, 1000) * secs * k;
                }
            }
            if b.shots_in > 0 {
                b.last_fire_in = self.tick;
            }
            // Men only steady once the fire has stopped for a minute.
            if self.tick.saturating_sub(b.last_fire_in) > 60 * TICKS_PER_SEC as u64 && b.suppression < fx(5, 100) {
                // Running men with the enemy close rally only round their general.
                let rate = match (b.morale == Morale::Routing && enemy_near, presence) {
                    (true, false) => ZERO,
                    (true, true) => fx(15, 10000),
                    _ => fx(3, 1000),
                };
                d_r += rate * rally_k * secs;
            }
            b.resolve = (b.resolve + d_r).clamp(ZERO, ONE);
            b.cohesion = (b.cohesion - hits / men0 - b.suppression * fx(3, 1000) * secs).max(fx(2, 10));
            b.shots_in = 0;
            b.hits_in = 0;
            let was = b.morale;
            b.morale = if b.alive == 0 { Morale::Routing } else { b.morale.next(b.resolve, enemy_near) };
            let broke = (b.morale == Morale::Routing && was != Morale::Routing).then_some(b.side);
            match b.morale {
                // A battalion with no one left stands where it fell. (It
                // used to run on for ever, until it left the island and its
                // distance overflowed: the campaign crash.)
                Morale::Routing if b.alive == 0 => {
                    b.dest = None;
                    b.road = None;
                    b.charge = None;
                }
                Morale::Routing => {
                    // Run from the nearest enemy; the battalion's order is gone.
                    let away = nearest_enemy.map_or(-b.facing, |e| (b.pos - e).norm());
                    // Men run as far as the shore and no further (a rout
                    // that ran on for days left the island and overflowed).
                    let edge = fxi(self.world.params.size_m as i64 - 64);
                    let to = b.pos + away.scale(fxi(200));
                    b.dest = Some(V2::new(to.x.clamp(fxi(64), edge), to.y.clamp(fxi(64), edge)));
                    b.task = None;
                    b.changing = None;
                    b.cohesion = b.cohesion.min(fx(25, 100));
                }
                Morale::Wavering if was == Morale::Routing => {
                    b.dest = None;
                }
                Morale::Wavering => {
                    // Wavering men will not go forward.
                    if let (Some(d), Some(e)) = (b.dest, nearest_enemy)
                        && d.dist(e) < b.pos.dist(e) {
                            b.dest = None;
                        }
                }
                _ => {}
            }
            if let Some(side) = broke {
                self.tally.routs_fire[side.foe().idx()] += 1;
            }
        }
    }

    /// Bayonets of battalion `d` that face `toward` from within `radius` of
    /// `at`: front-two-rank men whose own facing points at it. Geometry, not
    /// a table: a square shows them on every side, a line only to its front.
    pub fn bayonets_facing(&self, d: usize, at: V2, toward: V2, radius: Fx) -> u32 {
        let b = &self.bns[d];
        let (first, men) = (b.first as usize, b.men as usize);
        (first..first + men)
            .filter(|&k| {
                self.soldiers.state[k] == SoldierState::Ok
                    && b.slots.can_fire(b.formation, self.soldiers.slot[k])
                    && self.soldiers.pos[k].dist(at) < radius
                    && self.soldiers.facing[k].dot((toward - self.soldiers.pos[k]).norm()) > fx(5, 10)
            })
            .count() as u32
    }

    /// Of the four directions round battalion `d` (front, right, rear, left),
    /// the one showing the fewest bayonets; ties go to the one nearest `from`.
    pub fn weakest_face(&self, d: usize, from: V2) -> V2 {
        let b = &self.bns[d];
        let dirs = [b.facing, b.facing.perp(), -b.facing, -b.facing.perp()];
        let reach = b.slots.line_frontage() / fxi(2) + fxi(60);
        let mut best = (u32::MAX, ZERO, b.facing);
        for dir in dirs {
            let probe = b.pos + dir.scale(reach);
            let n = self.bayonets_facing(d, probe, probe, reach + fxi(40));
            let near = -probe.dist(from);
            if n < best.0 || (n == best.0 && near > best.1) {
                best = (n, near, dir);
            }
        }
        best.2
    }

    /// The chance that attacker `i` breaks defender `j` at `contact`, with
    /// the attacker's front at `front` (otherwise the attacker gives way).
    fn shock_odds(&self, i: usize, j: usize, contact: V2, front: V2) -> Fx {
        let (a, d) = (&self.bns[i], &self.bns[j]);
        let ar = &self.armies[a.side.idx()].rules;
        // M11: the pas de charge drives foot; cuirassiers weigh in on horse.
        let weight = if a.kind == Arm::Cavalry { ar.cav_shock_pct } else { ar.shock_pct };
        let impetus = a.resolve * a.cohesion * a.quality * shock_mass(a.formation, a.kind) * a.kind.charge_speed()
            * fx(weight, 100);
        let bayonets = fxi(self.bayonets_facing(j, contact, front, fxi(20)) as i64);
        let wall = (bayonets / fxi(30)).min(ONE);
        // M11: lances outreach the bayonet.
        let refusal = if a.kind == Arm::Cavalry { fx(36, 10) * fx(ar.cav_refusal_pct, 100) } else { fx(8, 10) };
        let hold = fx(4, 10) + wall * refusal;
        let volley = if d.volley_tick <= self.tick && self.tick - d.volley_tick < 10 * TICKS_PER_SEC as u64 { fx(13, 10) } else { ONE };
        let works = ONE
            + self
                .works
                .iter()
                .filter(|w| w.side == d.side && w.pos.dist(contact) < fxi(30))
                .map(|w| w.cover())
                .max()
                .unwrap_or(ZERO);
        let steadiness = d.resolve * d.cohesion * d.quality * hold * volley * works;
        let ratio = impetus / (impetus + steadiness).max(fx(1, 100));
        (ratio - fx(1, 2)) * fxi(3) + fx(1, 2)
    }

    /// M11: the odds a charge by `a` breaks `d` if it struck now, at the
    /// defender's man nearest the attacker (for tests and the HUD).
    pub fn charge_odds(&self, a: usize, d: usize) -> Fx {
        let b = &self.bns[a];
        let front = b.pos + b.facing.scale(b.slots.slot(b.formation, 0).1);
        let (df, dm) = (self.bns[d].first as usize, self.bns[d].men as usize);
        let contact = (df..df + dm)
            .filter(|&k| self.soldiers.state[k] == SoldierState::Ok)
            .map(|k| self.soldiers.pos[k])
            .min_by_key(|p| p.dist(front))
            .unwrap_or(self.bns[d].pos);
        self.shock_odds(a, d, contact, front)
    }

    /// Shock: a formed body closing on an enemy is resolved before contact.
    /// The attacker's impetus (resolve, order, mass, speed) meets the
    /// defender's steadiness (resolve, order, the bayonets actually facing
    /// the attack, a volley given at the right moment, works). One side gives
    /// way; most charges end before steel meets. Horses refuse a hedge of
    /// bayonets, so steadiness against cavalry rests on those bayonets.
    pub(crate) fn shock_step(&mut self) {
        let n = self.bns.len();
        let mut results: Vec<(usize, usize)> = Vec::new();
        for i in 0..n {
            let a = &self.bns[i];
            if (a.dest.is_none() && a.charge.is_none()) || a.morale >= Morale::Wavering || a.changing.is_some() || a.alive == 0 || a.kind == Arm::Artillery {
                continue;
            }
            if self.tick < a.shock_ready {
                continue;
            }
            let front = a.pos + a.facing.scale(a.slots.slot(a.formation, 0).1);
            for (j, d) in self.bns.iter().enumerate() {
                let reach = d.slots.line_frontage() / fxi(2) + fxi(60);
                if d.side == a.side || d.alive == 0 || d.morale == Morale::Routing || d.pos.dist(front) > reach {
                    continue;
                }
                // Contact point: the defender's man nearest the attacker's front.
                let (df, dm) = (d.first as usize, d.men as usize);
                let Some(contact) = (df..df + dm)
                    .filter(|&k| self.soldiers.state[k] == SoldierState::Ok)
                    .map(|k| self.soldiers.pos[k])
                    .min_by_key(|p| p.dist(front))
                else {
                    continue;
                };
                if contact.dist(front) > fxi(15) || (contact - a.pos).norm().dot(a.facing) < fx(5, 10) {
                    continue;
                }
                let p = self.shock_odds(i, j, contact, front);
                let roll = self.morale_rng.unit();
                results.push(if roll < p { (j, i) } else { (i, j) });
                break;
            }
        }
        for (lose, win) in results {
            if self.bns[lose].morale != Morale::Routing {
                self.tally.routs_shock[self.bns[win].side.idx()] += 1;
                if self.bns[win].kind == Arm::Cavalry {
                    self.tally.routs_horse[self.bns[win].side.idx()] += 1;
                }
            }
            let l = &mut self.bns[lose];
            l.resolve = (l.resolve - fx(55, 100)).max(ZERO);
            l.cohesion = (l.cohesion - fx(3, 10)).max(fx(2, 10));
            l.shock_ready = self.tick + 30 * TICKS_PER_SEC as u64;
            l.dest = None;
            l.charge = None;
            l.shocks_lost += 1;
            // The side that gives way goes: a repulsed charge or a broken line.
            l.morale = Morale::Routing;
            // M11: trained squadrons rally on the trumpet sooner.
            let reform_s = if self.bns[win].kind == Arm::Cavalry { self.rules(self.bns[win].side).cav_reform_s } else { 30 };
            let w = &mut self.bns[win];
            w.resolve = (w.resolve + fx(10, 100)).min(ONE);
            w.shock_ready = self.tick + (reform_s * TICKS_PER_SEC) as u64;
            if w.charge.is_some() {
                w.charge = None;
                w.dest = None;
            }
        }
    }

    /// Note where a shot struck, for the renderer (see [`Sim::impacts`]).
    pub(crate) fn impact(&mut self, kind: crate::ImpactKind, from: V2, at: V2) {
        if self.impacts.len() < crate::IMPACT_CAP {
            self.impacts.push(crate::Impact { tick: self.tick, kind, from, at });
        }
    }

    /// True when every battalion of `side` is routing or destroyed.
    pub fn side_broken(&self, side: Side) -> bool {
        self.bns.iter().filter(|b| b.side == side).all(|b| b.morale == Morale::Routing || b.alive == 0)
    }

    /// Men of `side` still standing.
    pub fn standing(&self, side: Side) -> u32 {
        self.bns.iter().filter(|b| b.side == side).map(|b| b.alive).sum()
    }
}
