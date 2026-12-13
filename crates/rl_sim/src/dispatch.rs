//! M8: operational dispatches. A marshal's orders to his corps ride.
//!
//! On campaign, a marshal's order to a unit beyond earshot of his
//! headquarters no longer takes effect at once: his staff write it out and a
//! rider carries it, at the side's courier speed slowed by the ground, to
//! wherever the unit now is. It is carried out when it arrives, if it still
//! makes sense then. A rider who passes near formed enemy troops can be
//! taken, and the captured papers tell the enemy where the unit was sent
//! (mechanic 15's "a captured copy also tells the enemy what you planned").
//!
//! **Send it three ways** (mechanic 15): an important order can go in up to
//! three copies, each by its own rider on a different line (straight, and
//! bowed out to the left and right). The first to arrive is obeyed; the rest
//! are dropped. More copies mean a surer, often quicker order, and more
//! papers for the enemy to find.
//!
//! The marshal's brain calls [`Sim::marshal_order`] instead of executing an
//! order directly. Dispatches are switched on per campaign (`enabled`); the
//! single-battle duels keep orders instant, as their marshal stands with his
//! army.

use crate::command::Contact;
use crate::{Arm, Command, Morale, Side, Sim, TICKS_PER_SEC};
use rl_core::{Fx, Rng, StateHasher, Stream, V2, fx, fxi, stream_seed};

/// Within this distance of a marshal's headquarters an order is given in
/// person: an aide rides it over in moments, so it needs no written
/// dispatch. Not the same as [`crate::command::EARSHOT_M`] (150 m), the
/// reach of a general's own voice on the battlefield.
pub const IN_PERSON_M: i64 = 300;
/// A rider within this distance of formed enemy troops may be taken.
pub const DANGER_M: i64 = 400;
/// Chance per second of being taken in danger, per mille (horse near: x3).
pub const TAKEN_PER_S_PM: i64 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dispatch {
    pub side: Side,
    pub pos: V2,
    /// A waypoint the rider makes for first (copies take different lines).
    pub via: Option<V2>,
    /// The unit it is for, and the order.
    pub to: u32,
    pub cmd: Command,
    /// Which order this copy carries (copies share it).
    pub order: u64,
    pub sent: u64,
}

#[derive(Clone, Debug, Default)]
pub struct Dispatches {
    /// Orders ride (campaigns) or are instant (duels, tests).
    pub enabled: bool,
    /// Copies each order is sent in, 1 to 3, per side.
    pub copies: [u8; 2],
    pub riding: Vec<Dispatch>,
    pub next_order: u64,
    /// Orders delivered, copies taken, per side; and the total delay of
    /// delivered orders in ticks (for the mean).
    pub delivered: [u32; 2],
    pub taken: [u32; 2],
    pub delay_ticks: [u64; 2],
    /// Orders already carried out (later copies are dropped).
    done: Vec<u64>,
    rng: Option<Rng>,
}

impl Dispatches {
    pub fn hash_into(&self, h: &mut StateHasher) {
        if !self.enabled {
            return;
        }
        h.u64(self.next_order);
        for d in &self.riding {
            h.v2(d.pos);
            h.u64(d.order << 20 ^ d.to as u64);
        }
        h.u64(self.delivered[0] as u64 | (self.delivered[1] as u64) << 32);
        h.u64(self.taken[0] as u64 | (self.taken[1] as u64) << 32);
    }

    /// Mean delay of a delivered order for `side`, in minutes.
    pub fn mean_delay_min(&self, side: Side) -> f64 {
        let s = side.idx();
        self.delay_ticks[s] as f64 / self.delivered[s].max(1) as f64 / (60 * TICKS_PER_SEC) as f64
    }
}

/// The unit an order is for, if it is for one.
pub(crate) fn unit_of(cmd: &Command) -> Option<u32> {
    match *cmd {
        Command::MoveTo { bn, .. }
        | Command::Halt { bn }
        | Command::SetFormation { bn, .. }
        | Command::RoadMarch { bn, .. }
        | Command::Charge { bn, .. }
        | Command::Dig { bn, .. } => Some(bn),
        _ => None,
    }
}

/// Where an order sends its unit, for captured papers.
pub(crate) fn destination(cmd: &Command) -> Option<V2> {
    match *cmd {
        Command::MoveTo { to, .. } => Some(to),
        Command::RoadMarch { spot, .. } => Some(spot),
        _ => None,
    }
}

impl Sim {
    /// Turn dispatches on for this sim, sending each order in `copies`.
    pub fn enable_dispatches(&mut self, copies: u8) {
        self.dispatch.enabled = true;
        self.dispatch.copies = [copies.clamp(1, 3); 2];
        self.dispatch.rng = Some(Rng::new(stream_seed(self.seed, Stream::Command, 0xD15)));
    }

    /// A marshal's order, given from headquarters at `hq`: checked now;
    /// within earshot, or for orders that are not for a unit (building,
    /// raising, doctrine), or when dispatches are off, carried out at once;
    /// otherwise written out and sent by rider. Not logged: a replay
    /// re-derives it.
    pub fn marshal_order(&mut self, side: Side, hq: V2, cmd: Command) -> bool {
        if self.check(cmd).is_err() {
            return false;
        }
        let unit = unit_of(&cmd);
        match unit {
            Some(bn) if self.dispatch.enabled && self.bns[bn as usize].pos.dist(hq) > fxi(IN_PERSON_M) => {
                let order = self.dispatch.next_order;
                self.dispatch.next_order += 1;
                let target = self.bns[bn as usize].pos;
                let side_dir = (target - hq).perp();
                let bow = (target - hq).len() * fx(3, 10);
                for k in 0..self.dispatch.copies[side.idx()].clamp(1, 3) {
                    let via = match k {
                        0 => None,
                        1 => Some(hq + (target - hq).scale(fx(1, 2)) + side_dir.norm().scale(bow)),
                        _ => Some(hq + (target - hq).scale(fx(1, 2)) - side_dir.norm().scale(bow)),
                    };
                    self.dispatch.riding.push(Dispatch { side, pos: hq, via, to: bn, cmd, order, sent: self.tick });
                }
                true
            }
            _ => {
                self.exec(cmd);
                true
            }
        }
    }

    /// Riders ride; the first copy to arrive is obeyed; riders near the
    /// enemy may be taken, and their papers read.
    pub(crate) fn dispatch_step(&mut self) {
        if !self.dispatch.enabled || self.dispatch.riding.is_empty() {
            return;
        }
        let per_s = self.tick.is_multiple_of(TICKS_PER_SEC as u64);
        let cond = self.weather.conditions();
        let riding = std::mem::take(&mut self.dispatch.riding);
        let mut keep = Vec::with_capacity(riding.len());
        for mut d in riding {
            if self.dispatch.done.contains(&d.order) {
                continue; // another copy got there first
            }
            let target = self.bns[d.to as usize].pos;
            let aim = d.via.unwrap_or(target);
            let going = Fx::from_num(self.world.going_in(d.pos, &cond).max(30)) / fxi(100);
            // M11: the semaphore line speeds dispatches between headquarters.
            let r = self.rules(d.side);
            d.pos = d.pos.approach(aim, r.courier_speed * fx(r.dispatch_pct, 100) * going * self.dtk());
            if d.via.is_some() && d.pos.dist(aim) < fxi(20) {
                d.via = None;
            }
            if d.via.is_none() && d.pos.dist(target) < fxi(25) {
                let s = d.side.idx();
                self.dispatch.done.push(d.order);
                self.dispatch.delivered[s] += 1;
                self.dispatch.delay_ticks[s] += self.tick - d.sent;
                let b = &self.bns[d.to as usize];
                if b.alive > 0 && b.morale != Morale::Routing && self.check(d.cmd).is_ok() {
                    self.exec(d.cmd);
                }
                continue;
            }
            if per_s {
                let mut chance = 0;
                for b in self.bns.iter().filter(|b| b.side != d.side && b.alive > 0 && !b.aggregated && b.morale != Morale::Routing) {
                    if b.pos.dist(d.pos) < fxi(DANGER_M) {
                        chance = chance.max(if b.kind == Arm::Cavalry { TAKEN_PER_S_PM * 3 } else { TAKEN_PER_S_PM });
                    }
                }
                // Aggregated columns on the road have their own vedettes too.
                if chance == 0
                    && self.bns.iter().any(|b| b.side != d.side && b.alive > 0 && b.aggregated && b.pos.dist(d.pos) < fxi(DANGER_M))
                {
                    chance = TAKEN_PER_S_PM;
                }
                if chance > 0 {
                    let rng = self.dispatch.rng.as_mut().expect("enabled dispatches have the rng");
                    // M9: a quiet minute is sixty seconds of danger.
                    let secs = (self.op_k / crate::TICKS_PER_SEC).max(1);
                    if rng.chance(fx((chance * secs).min(500), 1000)) {
                        self.papers_taken(&d);
                        continue;
                    }
                }
            }
            keep.push(d);
        }
        self.dispatch.riding = keep;
        // Forget carried-out orders once no copy of them is riding.
        let riding = &self.dispatch.riding;
        self.dispatch.done.retain(|o| riding.iter().any(|d| d.order == *o));
    }

    /// Where a side's marshal writes his orders: with the officer who leads
    /// his army, else wherever the side's headquarters is.
    pub fn marshal_hq(&self, side: Side) -> V2 {
        self.campaign
            .as_ref()
            .and_then(|c| c.marshals.iter().find(|m| m.side == side))
            .and_then(|m| self.officers.get(m.officer as usize))
            .map_or_else(|| self.hq_pos(side), |o| o.pos)
    }

    /// A copy is taken: the captor learns where the unit was sent.
    fn papers_taken(&mut self, d: &Dispatch) {
        self.dispatch.taken[d.side.idx()] += 1;
        let Some(dest) = destination(&d.cmd) else { return };
        let b = &self.bns[d.to as usize];
        let c = Contact { bn: b.id, kind: b.kind, pos: dest, strength: (b.alive + 25) / 50 * 50, seen: self.tick, routing: false, formation: b.formation, shaken: false };
        let belief = &mut self.belief[d.side.foe().idx()];
        match belief.iter_mut().find(|k| k.bn == c.bn) {
            Some(k) => *k = c,
            None => belief.push(c),
        }
    }
}
