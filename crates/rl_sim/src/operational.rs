//! M9: the operational step.
//!
//! Most campaign days no one fights. Every battalion is a column aggregate
//! far from the enemy, so nothing needs a quarter-second tick: a **quiet**
//! step covers a whole minute. Columns march a minute's road, riders ride a
//! minute, the ground dries a minute, and the hourly economy and the
//! marshals run as before. The battle systems and the men themselves are not
//! stepped at all.
//!
//! Whether a step is quiet depends only on sim state, and quiet steps start
//! only on whole minutes, so a replay takes exactly the steps the game took
//! and reaches the same hash. Commands are applied between steps, so a
//! command given on a quiet day falls on a whole minute too.
//!
//! Armies that have found each other but keep out of cannon shot, steady,
//! with no shot fired for ten minutes, are quiet too: a standoff or a march
//! round the enemy's flank can last a day. Their men are set in their
//! places at the end of each quiet minute. As soon as anyone fires, wavers,
//! charges or comes within reach of the enemy, or smoke hangs anywhere,
//! steps go back to single ticks: battles are as they were.

use crate::{Arm, Morale, Sim, SoldierState, TICKS_PER_SEC, dt};
use rl_core::{Fx, V2, fxi};

/// Ticks in one quiet step: a minute.
pub const OP_TICKS: u64 = 60 * TICKS_PER_SEC as u64;
/// Out of reach: guns carry 1 km; muskets and a horseman's dash far less.
pub const GUN_REACH_M: i64 = crate::artillery::ROUND_SHOT_RANGE;
pub const SMALL_REACH_M: i64 = 400;
/// ...and once no one has fired for this long.
pub const QUIET_AFTER_FIRE_S: i64 = 600;

/// A generous walking pace, metres a second, for the reach test.
fn pace_m_s(kind: Arm, horse_guns: bool) -> i64 {
    match kind {
        Arm::Cavalry => 4,
        Arm::Artillery if horse_guns => 4,
        _ => 2,
    }
}

impl Sim {
    /// Can this step be a quiet minute?
    pub fn quiet(&self) -> bool {
        self.op_step
            && self.lod
            && self.campaign.is_some()
            && self.tick.is_multiple_of(OP_TICKS)
            && self.smoke.clear()
            && self
                .bns
                .iter()
                .all(|b| b.alive == 0 || (b.aggregated && b.charge.is_none()))
            || self.standoff_quiet()
    }

    /// In contact but out of reach: every resolved battalion steady, not
    /// changing formation, out of cannon shot, and nobody has fired for ten
    /// minutes.
    fn standoff_quiet(&self) -> bool {
        if !(self.op_step && self.lod && self.campaign.is_some() && self.tick.is_multiple_of(OP_TICKS) && self.smoke.clear()) {
            return false;
        }
        let calm = (QUIET_AFTER_FIRE_S * TICKS_PER_SEC) as u64;
        let mut resolved = Vec::new();
        for (i, b) in self.bns.iter().enumerate() {
            if b.alive == 0 {
                continue;
            }
            if b.volley_tick <= self.tick && self.tick - b.volley_tick < calm {
                return false;
            }
            if b.charge.is_some() {
                return false;
            }
            if !b.aggregated {
                if b.morale != Morale::Steady {
                    return false;
                }
                resolved.push(i);
            }
        }
        let horse = [self.armies[0].rules.has(rl_rules::Unlock::HorseArtillery), self.armies[1].rules.has(rl_rules::Unlock::HorseArtillery)];
        resolved.iter().all(|&i| {
            let b = &self.bns[i];
            self.bns.iter().filter(|e| e.side != b.side && e.alive > 0).all(|e| {
                let guns = b.kind == Arm::Artillery || e.kind == Arm::Artillery;
                // Out of reach now, and still out of reach a minute on.
                let reach = if guns { GUN_REACH_M } else { SMALL_REACH_M } + 60 * (pace_m_s(b.kind, horse[b.side.idx()]) + pace_m_s(e.kind, horse[e.side.idx()]));
                e.pos.dist(b.pos) > fxi(reach)
            })
        })
    }

    /// After a quiet minute: men of resolved battalions stand in their places.
    pub(crate) fn place_men(&mut self) {
        for b in self.bns.iter().filter(|b| !b.aggregated && b.alive > 0) {
            for k in b.first as usize..(b.first + b.men) as usize {
                if self.soldiers.state[k] != SoldierState::Ok {
                    continue;
                }
                let (r, f) = b.slots.slot(b.formation, self.soldiers.slot[k]);
                self.soldiers.pos[k] = b.pos + V2::local_to_world(b.facing, r, f);
                self.soldiers.facing[k] = b.facing;
            }
        }
    }

    /// Why this step is not quiet (for probes), or None if it is.
    pub fn not_quiet_why(&self) -> Option<String> {
        if self.quiet() {
            return None;
        }
        if !self.smoke.clear() {
            return Some("smoke".into());
        }
        let calm = (QUIET_AFTER_FIRE_S * TICKS_PER_SEC) as u64;
        for (i, b) in self.bns.iter().enumerate().filter(|(_, b)| b.alive > 0) {
            if b.volley_tick <= self.tick && self.tick - b.volley_tick < calm {
                return Some(format!("{i} fired"));
            }
            if b.charge.is_some() {
                return Some(format!("{i} charging"));
            }
            if !b.aggregated && b.morale != Morale::Steady {
                return Some(format!("{i} {:?}", b.morale));
            }
        }
        Some("in reach".into())
    }

    /// Ticks the step now running covers.
    pub fn step_ticks(&self) -> u64 {
        self.op_k as u64
    }

    /// Seconds the step now running covers, as a sim time step.
    pub(crate) fn dtk(&self) -> Fx {
        dt() * fxi(self.op_k)
    }
}
