//! S2: army will, and how a battle ends.
//!
//! Period battles rarely ended with an army destroyed. They ended when one
//! side's will to go on was spent, or at nightfall, when the side that had
//! had the worse of the day drew off under cover of the dark and left the
//! field to the other. This module keeps each side's **army will** for the
//! battle being fought and decides it:
//!
//! - **Broken:** half an army's foot running at once (or all but gone).
//! - **Spent:** its will falls to [`SPENT`]: too many men lost, too many
//!   running, too many guns gone.
//! - **Nightfall:** at dusk the side with less will leaves the field.
//!
//! Will is read from the field, not a hidden counter: it falls with the men
//! a side has lost since the battle began, the men of its battalions now
//! running, and the guns it has lost, and it climbs back as running
//! battalions rally. A battle begins with the first shot fired. A lull does
//! not end it while the armies are within [`CONTACT_M`] of each other; it
//! lapses (undecided) only when no one has fired for [`LAPSE_MIN`] minutes
//! and they have drawn apart.

use crate::{Arm, Morale, Side, Sim, TICKS_PER_SEC};
use rl_core::StateHasher;

/// Army will at the start of a battle, per mille.
pub const FULL: i32 = 1000;
/// An army whose will falls to this leaves the field.
pub const SPENT: i32 = 300;
/// A battle with no shot fired for this long, and the armies out of
/// contact, has lapsed, undecided.
pub const LAPSE_MIN: u64 = 30;
/// Armies with formed troops this close are still in contact: a battle
/// between them goes on to a decision or to dusk, even through a lull.
pub const CONTACT_M: i64 = 2_000;
/// Civil dusk falls this long after sunset, minutes.
pub const DUSK_AFTER_SUNSET_MIN: i64 = 35;

/// Why an army left the field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Cause {
    /// Half its foot running at once.
    Broken,
    /// Its will ran out.
    Spent,
    /// At dusk it had less will than the enemy.
    Nightfall,
}

impl Cause {
    pub fn name(self) -> &'static str {
        match self {
            Cause::Broken => "broken",
            Cause::Spent => "will spent",
            Cause::Nightfall => "withdrew at nightfall",
        }
    }
}

/// How a battle ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Verdict {
    /// The side that left the field; `None` when the battle lapsed or both
    /// armies gave way at once.
    pub loser: Option<Side>,
    pub cause: Option<Cause>,
    /// Tick the battle began and the tick it was decided.
    pub began: u64,
    pub ended: u64,
    /// Each side's will when it ended.
    pub will: [i32; 2],
}

impl Verdict {
    pub fn winner(&self) -> Option<Side> {
        self.loser.map(Side::foe)
    }
}

/// The battle being fought.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Battle {
    pub began: u64,
    /// Tick of dusk on the day it is fought (the next dusk if it began after one).
    pub dusk: u64,
    /// Men each side had standing (not running) when it began.
    pub start_men: [u32; 2],
    /// Batteries each side had in action when it began.
    pub start_guns: [u32; 2],
    /// Army will now, per mille.
    pub will: [i32; 2],
    /// Last tick anyone fired.
    pub last_fire: u64,
}

/// Army will: the battle in progress, and every battle decided so far.
#[derive(Clone, Debug, Default)]
pub struct ArmyWill {
    pub battle: Option<Battle>,
    pub history: Vec<Verdict>,
}

impl ArmyWill {
    /// The last verdict, if any.
    pub fn last(&self) -> Option<&Verdict> {
        self.history.last()
    }

    /// Will of `side` in the battle being fought (full when there is none).
    pub fn will(&self, side: Side) -> i32 {
        self.battle.as_ref().map_or(FULL, |b| b.will[side.idx()])
    }

    pub fn hash_into(&self, h: &mut StateHasher) {
        if let Some(b) = &self.battle {
            h.u64(b.began);
            h.u64(b.dusk);
            h.u64(b.last_fire);
            for s in 0..2 {
                h.u64(b.start_men[s] as u64 | (b.start_guns[s] as u64) << 32);
                h.u64(b.will[s] as u32 as u64);
            }
        }
        h.u64(self.history.len() as u64);
        for v in &self.history {
            h.u64(v.loser.map_or(9, |s| s as u64) | v.cause.map_or(9, |c| c as u64) << 4);
            h.u64(v.began ^ v.ended.rotate_left(32));
        }
    }
}

/// Minutes from solar noon to sunset at the summer solstice, minus six
/// hours, for latitudes 0, 5, ... 65 degrees (from cos H = -tan(lat) tan(23.44)).
const SOLSTICE_EXTRA_MIN: [i64; 14] = [0, 9, 18, 27, 36, 47, 58, 71, 85, 103, 124, 153, 195, 274];

/// Integer sine of `deg` degrees, per mille (Bhaskara I's approximation,
/// within 0.2%).
fn sin_pm(deg: i64) -> i64 {
    let d = deg.rem_euclid(360);
    let (x, sign) = if d < 180 { (d, 1) } else { (d - 180, -1) };
    sign * 4000 * x * (180 - x) / (40_500 - x * (180 - x))
}

/// Seconds after midnight (solar time) of civil dusk on `day_of_year` at
/// `latitude_e2` (hundredths of a degree). Integer maths only.
pub fn dusk_s(day_of_year: u16, latitude_e2: i32) -> i64 {
    let lat = (latitude_e2.unsigned_abs() as i64).min(6499);
    let (i, frac) = ((lat / 500) as usize, lat % 500);
    let extra = SOLSTICE_EXTRA_MIN[i] + (SOLSTICE_EXTRA_MIN[i + 1] - SOLSTICE_EXTRA_MIN[i]) * frac / 500;
    // Day length swings with the season: longest at the June solstice (day 172).
    let season = sin_pm((day_of_year as i64 - 81) * 360 / 365);
    let season = if latitude_e2 < 0 { -season } else { season };
    let half_day_min = 360 + extra * season / 1000;
    12 * 3600 + (half_day_min + DUSK_AFTER_SUNSET_MIN) * 60
}

impl Sim {
    /// Seconds of the world clock since the start of day 0 of the scenario.
    fn clock_s(&self) -> i64 {
        self.clock.start_s + self.tick as i64 / TICKS_PER_SEC
    }

    /// Tick of the first dusk at or after `tick`.
    fn next_dusk(&self, tick: u64) -> u64 {
        let tps = TICKS_PER_SEC as u64;
        let now_s = self.clock.start_s + (tick / tps) as i64;
        let day = now_s.div_euclid(86_400);
        let doy = ((self.clock.day_of_year as i64 - 1 + day).rem_euclid(365) + 1) as u16;
        let mut dusk = day * 86_400 + dusk_s(doy, self.clock.latitude_e2);
        if dusk <= now_s {
            let doy2 = (doy % 365) + 1;
            dusk = (day + 1) * 86_400 + dusk_s(doy2, self.clock.latitude_e2);
        }
        ((dusk - self.clock.start_s).max(0) as u64) * tps
    }

    /// Men standing (alive, not running) and batteries in action, per side.
    fn standing_now(&self) -> ([u32; 2], [u32; 2], [u32; 2]) {
        let (mut men, mut running, mut guns) = ([0u32; 2], [0u32; 2], [0u32; 2]);
        for b in self.bns.iter().filter(|b| b.alive > 0) {
            let s = b.side.idx();
            if b.morale == Morale::Routing {
                running[s] += b.alive;
            } else {
                men[s] += b.alive;
                if b.kind == Arm::Artillery && b.alive * 2 >= b.men {
                    guns[s] += 1;
                }
            }
        }
        (men, running, guns)
    }

    /// Are formed troops of the two sides within [`CONTACT_M`] of each other?
    pub fn in_contact(&self) -> bool {
        let formed = |s: Side| self.bns.iter().filter(move |b| b.side == s && b.alive > 0 && b.morale != Morale::Routing);
        let reach = rl_core::fxi(CONTACT_M);
        formed(Side::French).any(|a| formed(Side::Allied).any(|b| a.pos.dist(b.pos) < reach))
    }

    /// Once a second: start a battle at the first shot, keep each side's
    /// will, and decide the battle when an army breaks, its will is spent, or
    /// dusk falls.
    pub(crate) fn will_step(&mut self) {
        if !self.tick.is_multiple_of(TICKS_PER_SEC as u64) {
            return;
        }
        let fired = self.bns.iter().any(|b| b.alive > 0 && b.volley_tick <= self.tick && self.tick - b.volley_tick < TICKS_PER_SEC as u64);
        let (men, running, guns) = self.standing_now();
        let Some(mut battle) = self.will.battle.take() else {
            if fired {
                self.will.battle = Some(Battle {
                    began: self.tick,
                    dusk: self.next_dusk(self.tick),
                    start_men: men,
                    start_guns: guns,
                    will: [FULL; 2],
                    last_fire: self.tick,
                });
            }
            return;
        };
        if fired {
            battle.last_fire = self.tick;
        }
        for s in 0..2 {
            let start = battle.start_men[s].max(1) as i64;
            // Men gone from the ranks: killed, wounded, or running.
            let lost = (start - (men[s] + running[s]) as i64).max(0) * 1000 / start;
            let run = running[s] as i64 * 1000 / start;
            let guns_lost = (battle.start_guns[s] as i64 - guns[s] as i64).max(0) * 1000 / (battle.start_guns[s].max(1) as i64);
            let w = FULL as i64 - lost * 3 / 2 - run - guns_lost / 5;
            battle.will[s] = w.clamp(0, FULL as i64) as i32;
        }
        let broken = [self.army_broken(Side::French), self.army_broken(Side::Allied)];
        let spent = [battle.will[0] <= SPENT, battle.will[1] <= SPENT];
        let decide = |loser: Option<Side>, cause: Option<Cause>| Verdict {
            loser,
            cause,
            began: battle.began,
            ended: self.tick,
            will: battle.will,
        };
        let verdict = match (broken, spent) {
            ([true, true], _) => Some(decide(None, Some(Cause::Broken))),
            ([true, false], _) => Some(decide(Some(Side::French), Some(Cause::Broken))),
            ([false, true], _) => Some(decide(Some(Side::Allied), Some(Cause::Broken))),
            (_, [true, true]) => {
                let loser = match battle.will[0].cmp(&battle.will[1]) {
                    std::cmp::Ordering::Less => Some(Side::French),
                    std::cmp::Ordering::Greater => Some(Side::Allied),
                    std::cmp::Ordering::Equal => None,
                };
                Some(decide(loser, Some(Cause::Spent)))
            }
            (_, [true, false]) => Some(decide(Some(Side::French), Some(Cause::Spent))),
            (_, [false, true]) => Some(decide(Some(Side::Allied), Some(Cause::Spent))),
            _ if self.tick >= battle.dusk => {
                let loser = match battle.will[0].cmp(&battle.will[1]) {
                    std::cmp::Ordering::Less => Some(Side::French),
                    std::cmp::Ordering::Greater => Some(Side::Allied),
                    std::cmp::Ordering::Equal => None,
                };
                Some(decide(loser, loser.map(|_| Cause::Nightfall)))
            }
            _ if self.tick.saturating_sub(battle.last_fire) >= LAPSE_MIN * 60 * TICKS_PER_SEC as u64 && !self.in_contact() => {
                Some(decide(None, None))
            }
            _ => None,
        };
        match verdict {
            Some(v) => self.will.history.push(v),
            None => self.will.battle = Some(battle),
        }
    }

    /// Did `side` leave the field in the last battle, within the last `ticks`?
    pub fn left_field(&self, side: Side, ticks: u64) -> bool {
        self.will.last().is_some_and(|v| v.loser == Some(side) && self.tick.saturating_sub(v.ended) <= ticks)
    }

    /// Clock seconds (for tests and the client).
    pub fn world_clock_s(&self) -> i64 {
        self.clock_s()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dusk_follows_the_season_and_latitude() {
        let h = |s: i64| s as f64 / 3600.0;
        // 50.7 N: about 20:50 at midsummer, 16:30 at midwinter, 18:35 at the equinox.
        let summer = h(dusk_s(172, 5068));
        let winter = h(dusk_s(355, 5068));
        let equinox = h(dusk_s(81, 5068));
        assert!((20.6..21.1).contains(&summer), "{summer}");
        assert!((16.2..16.9).contains(&winter), "{winter}");
        assert!((18.4..18.8).contains(&equinox), "{equinox}");
        // At the equator the day hardly changes.
        assert!((h(dusk_s(172, 0)) - h(dusk_s(355, 0))).abs() < 0.01);
    }

    #[test]
    fn sine_is_close() {
        for d in (0..360).step_by(15) {
            let exact = (d as f64).to_radians().sin() * 1000.0;
            assert!((sin_pm(d) as f64 - exact).abs() < 3.0, "{d}");
        }
    }
}
