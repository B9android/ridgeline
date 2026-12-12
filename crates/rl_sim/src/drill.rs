//! Fire control and the manual exercise of the musket.
//!
//! **Fire control** is how a battalion's officers let its muskets go. Each
//! battalion has a [`FireMode`] and a small state machine ([`FireControl`]):
//!
//! - *At will* (the default, and how men fire once a fight is hot): every man
//!   in the firing ranks fires as soon as he has loaded.
//! - *By battalion volley*: the officers wait until most of the firing ranks
//!   have loaded, then give "make ready" (a second), "present" (most of a
//!   second) and "fire": every loaded man in the firing ranks fires at once.
//! - *By rank*: the same cycle, rank by rank, the ranks taking turns (or the
//!   other rank, if it has loaded first), so the fire rolls on.
//!
//! Volleys are slower (the battalion waits for its slowest loaders) but are
//! aimed on the word of command, and a mass of balls arriving together shakes
//! the men it falls on more than the same balls dribbling in.
//!
//! **The drill** is the manual exercise every man goes through after each
//! shot: recover, half-cock and prime, cast about, tear the cartridge and
//! pour, draw the rammer and ram, return the rammer, shoulder, make ready and
//! present. [`Sim::drill`] says where in that cycle a man is, from his reload
//! clock; the renderer turns it into a pose. It is a read-out only: nothing
//! here feeds back into the sim beyond the reload clock that already exists.
//!
//! **Closing the ranks**: when men fall, the sergeants close the files on the
//! centre ([`Sim::close_ranks`]): the living take the front slots, so the
//! firing ranks stay full and the line shortens rather than going ragged.

use crate::{Arm, Formation, Morale, Sim, SoldierState, TICKS_PER_SEC};

/// How a battalion's officers control its fire.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum FireMode {
    #[default]
    AtWill,
    Volley,
    ByRank,
}

impl FireMode {
    pub const ALL: [FireMode; 3] = [FireMode::AtWill, FireMode::Volley, FireMode::ByRank];

    pub fn name(self) -> &'static str {
        match self {
            FireMode::AtWill => "fire at will",
            FireMode::Volley => "volley",
            FireMode::ByRank => "fire by rank",
        }
    }

    pub fn from_u8(v: u8) -> Option<FireMode> {
        FireMode::ALL.get(v as usize).copied()
    }

    /// The next mode in the cycle (the HUD and the V key step through them).
    pub fn next(self) -> FireMode {
        FireMode::ALL[(self as usize + 1) % FireMode::ALL.len()]
    }

    /// Spread of aim for fire in this mode, per cent (on the word of command
    /// men take their time over the present).
    pub fn aim_pct(self) -> i64 {
        match self {
            FireMode::AtWill => 100,
            FireMode::Volley => 85,
            FireMode::ByRank => 92,
        }
    }

    /// Weight, per cent, of each ball fired in this mode on the target's
    /// nerves: a volley's balls arrive together.
    pub fn shock_pct(self) -> u32 {
        match self {
            FireMode::AtWill => 100,
            FireMode::Volley => 160,
            FireMode::ByRank => 130,
        }
    }
}

/// Where a battalion is in its volley cycle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Stage {
    /// Men loading; the officers wait for the group to be ready.
    #[default]
    Loading,
    /// "Make ready!": muskets brought up, cocked.
    Ready,
    /// "Present!": levelled. Fires when `until` comes.
    Present,
}

/// A battalion's fire control: its mode and where it is in the cycle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct FireControl {
    pub mode: FireMode,
    pub stage: Stage,
    /// Tick the current stage ends (or, loading, the earliest the next group
    /// may make ready).
    pub until: u64,
    /// By rank: the rank whose turn it is (0 front, 1 second).
    pub rank: u8,
    /// Tick of the last word "fire!" (u64::MAX: never), for the HUD and sound.
    pub fired: u64,
}

/// "Make ready" lasts three quarters of a second, "present" half.
pub const READY_TICKS: u64 = 3;
pub const PRESENT_TICKS: u64 = 2;
/// By rank: at least this long between one rank's fire and the next's word.
pub const RANK_GAP_TICKS: u64 = TICKS_PER_SEC as u64;
/// By rank: with no fire for this long, the rank with more men loaded fires.
pub const STALE_TICKS: u64 = 8 * TICKS_PER_SEC as u64;
/// The officers give the word when this share of the group has loaded.
pub const READY_PCT: u32 = 75;
/// Ranks close every this many ticks, if men have fallen since.
pub const CLOSE_EVERY: u64 = 2 * TICKS_PER_SEC as u64;

/// What a man's musket is doing, for drawing him.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Drill {
    /// Shouldered (also: not in a firing rank, or out of the fight).
    Shoulder,
    /// Made ready: musket up before the face, cocked, waiting for "present".
    Ready,
    /// Levelled at the enemy, waiting for "fire" (or, at will, about to).
    Present,
    /// In the reload cycle after a shot, 0..1: fire and recoil, prime,
    /// load, ram, return the rammer, shoulder, make ready, present.
    Cycle(f32),
}

/// Fractions of the reload cycle where each step of the manual begins.
/// Shared with the figure shader's keyframes (`figure.wesl`).
pub mod manual {
    pub const RECOVER: f32 = 0.05;
    pub const PRIME: f32 = 0.12;
    pub const LOAD: f32 = 0.20;
    pub const RAM: f32 = 0.40;
    pub const RETURN: f32 = 0.70;
    pub const SHOULDER: f32 = 0.82;
    pub const READY: f32 = 0.92;
}

impl Drill {
    /// The step of the manual, by name (for the HUD and tests).
    pub fn step_name(self) -> &'static str {
        use manual::*;
        match self {
            Drill::Shoulder => "shouldered",
            Drill::Ready => "make ready",
            Drill::Present => "present",
            Drill::Cycle(f) if f < RECOVER => "fire",
            Drill::Cycle(f) if f < PRIME => "recover",
            Drill::Cycle(f) if f < LOAD => "half-cock and prime",
            Drill::Cycle(f) if f < RAM => "cast about and load",
            Drill::Cycle(f) if f < RETURN => "draw rammer and ram",
            Drill::Cycle(f) if f < SHOULDER => "return rammer",
            Drill::Cycle(f) if f < READY => "shoulder",
            Drill::Cycle(_) => "make ready",
        }
    }
}

impl Sim {
    /// Rank (0 front) of a man's slot in his battalion's formation.
    pub fn rank_of(&self, k: usize) -> u32 {
        let b = &self.bns[self.soldiers.bn[k] as usize];
        let s = self.soldiers.slot[k];
        match b.formation {
            Formation::Square => {
                let per_face = (b.slots.companies * b.slots.per_company).div_ceil(4);
                (s % per_face) % b.slots.ranks
            }
            _ => (s % b.slots.per_company) % b.slots.ranks,
        }
    }

    /// Where man `k` is in the manual exercise, `sub` ticks (0..1) after the
    /// current tick (the renderer's blend between ticks).
    pub fn drill(&self, k: usize, sub: f32) -> Drill {
        let s = &self.soldiers;
        let b = &self.bns[s.bn[k] as usize];
        if b.kind != Arm::Infantry || b.aggregated || s.state[k] != SoldierState::Ok {
            return Drill::Shoulder;
        }
        let fired = s.fired[k];
        if fired != u64::MAX && s.reload[k] > 0 {
            // The reload clock counts down every tick, so the cycle's length
            // is what has passed plus what is left.
            let gone = self.tick.saturating_sub(fired) as f32 + sub;
            let total = self.tick.saturating_sub(fired) as f32 + s.reload[k] as f32;
            return Drill::Cycle((gone / total.max(1.0)).clamp(0.0, 0.999));
        }
        if b.target.is_none() || b.dest.is_some() || b.morale == Morale::Routing || !b.slots.can_fire(b.formation, s.slot[k]) {
            return Drill::Shoulder;
        }
        let fc = b.fire;
        let mine = fc.mode != FireMode::ByRank || self.rank_of(k) == fc.rank as u32;
        match (fc.mode, fc.stage) {
            (FireMode::AtWill, _) => Drill::Present,
            (_, Stage::Ready) if mine => Drill::Ready,
            (_, Stage::Present) if mine => Drill::Present,
            // Loaded, waiting their turn: muskets made ready by rank, else shouldered.
            (FireMode::ByRank, _) => Drill::Ready,
            _ => Drill::Shoulder,
        }
    }

    /// Step a battalion's volley cycle for this tick. Returns the rank the
    /// officers let fire this tick: `Some(None)` all firing ranks,
    /// `Some(Some(r))` rank `r` only, `None` no one (or, at will, ignored).
    pub(crate) fn fire_control(&mut self, i: usize) -> Option<Option<u32>> {
        let tick = self.tick;
        let fc = self.bns[i].fire;
        if fc.mode == FireMode::AtWill {
            return Some(None);
        }
        let group = (fc.mode == FireMode::ByRank).then_some(fc.rank as u32);
        let b = &self.bns[i];
        let (first, men) = (b.first as usize, b.men as usize);
        let fc = &mut self.bns[i].fire;
        match fc.stage {
            Stage::Loading => {
                if tick < fc.until {
                    return None;
                }
                // Men of each of the two firing ranks: in the ranks, loaded.
                let (mut eligible, mut loaded) = ([0u32; 2], [0u32; 2]);
                let b = &self.bns[i];
                for k in first..first + men {
                    let s = &self.soldiers;
                    if s.state[k] != SoldierState::Ok || s.ammo[k] == 0 || !b.slots.can_fire(b.formation, s.slot[k]) {
                        continue;
                    }
                    let r = (self.rank_of(k) as usize).min(1);
                    eligible[r] += 1;
                    loaded[r] += (s.reload[k] == 0) as u32;
                }
                let ready = |r: usize| eligible[r] > 0 && loaded[r] * 100 >= eligible[r] * READY_PCT;
                let fc = &mut self.bns[i].fire;
                let go = match group {
                    None => {
                        let (e, l) = (eligible[0] + eligible[1], loaded[0] + loaded[1]);
                        e > 0 && l * 100 >= e * READY_PCT
                    }
                    // The rank whose turn it is, or the other if it is ready first.
                    Some(r) if ready(r as usize) => true,
                    Some(r) if ready(1 - r as usize) => {
                        fc.rank = 1 - r as u8;
                        true
                    }
                    // Men closing up move between the ranks, so a rank can
                    // stall short of ready: after a while the officers give
                    // the word to whichever rank has more loaded.
                    Some(_) if fc.fired != u64::MAX && tick >= fc.fired + STALE_TICKS && loaded[0] + loaded[1] > 0 => {
                        fc.rank = if loaded[1] > loaded[0] { 1 } else { 0 };
                        true
                    }
                    Some(_) => false,
                };
                if go {
                    fc.stage = Stage::Ready;
                    fc.until = tick + READY_TICKS;
                }
                None
            }
            Stage::Ready => {
                if tick >= fc.until {
                    fc.stage = Stage::Present;
                    fc.until = tick + PRESENT_TICKS;
                }
                None
            }
            Stage::Present => {
                if tick < fc.until {
                    return None;
                }
                let group = (fc.mode == FireMode::ByRank).then_some(fc.rank as u32);
                fc.stage = Stage::Loading;
                fc.fired = tick;
                if fc.mode == FireMode::ByRank {
                    fc.rank = (fc.rank + 1) % 2;
                    fc.until = tick + RANK_GAP_TICKS;
                } else {
                    fc.until = 0;
                }
                Some(group)
            }
        }
    }

    /// Men reload whether or not there is anyone to shoot at: a battalion
    /// that lost its target, or is moving, goes on loading.
    pub(crate) fn reload_idle(&mut self, i: usize) {
        let b = &self.bns[i];
        if b.kind != Arm::Infantry || b.aggregated {
            return;
        }
        let (first, men) = (b.first as usize, b.men as usize);
        for r in &mut self.soldiers.reload[first..first + men] {
            *r = r.saturating_sub(1);
        }
        let fc = &mut self.bns[i].fire;
        fc.stage = Stage::Loading;
    }

    /// Close the ranks of every battalion that has lost men since it last
    /// closed (every couple of seconds).
    pub(crate) fn close_ranks_step(&mut self) {
        if !self.tick.is_multiple_of(CLOSE_EVERY) {
            return;
        }
        for i in 0..self.bns.len() {
            let b = &self.bns[i];
            if b.alive >= b.closed || b.alive == 0 || b.aggregated || b.kind == Arm::Artillery || b.changing.is_some() || b.morale == Morale::Routing {
                continue;
            }
            self.close_ranks(i);
        }
    }

    /// Give battalion `i`'s men still in the ranks the slots that keep its
    /// firing ranks full: a line closes its files on the centre, a column
    /// fills from the head, a square closes each face on its own middle. Men
    /// keep their order, so each steps only as far as the gap beside him.
    pub fn close_ranks(&mut self, i: usize) {
        let b = &self.bns[i];
        let (first, men, slots, f) = (b.first as usize, b.men as usize, b.slots, b.formation);
        let cap = (slots.companies * slots.per_company) as usize;
        let ranks = slots.ranks.max(1) as usize;
        let mut live: Vec<usize> = (first..first + men).filter(|&k| self.soldiers.state[k] == SoldierState::Ok).collect();
        live.sort_by_key(|&k| self.soldiers.slot[k]);
        let n = live.len();
        let mut taken = vec![false; men.max(cap)];
        fn put(soldiers: &mut crate::Soldiers, taken: &mut [bool], k: usize, s: usize) {
            soldiers.slot[k] = s as u32;
            taken[s] = true;
        }
        if n <= cap {
            match f {
                Formation::Line => {
                    for (&k, s) in live.iter().zip(line_slots(&slots, n)) {
                        put(&mut self.soldiers, &mut taken, k, s);
                    }
                }
                Formation::Column => {
                    for (j, &k) in live.iter().enumerate() {
                        put(&mut self.soldiers, &mut taken, k, j);
                    }
                }
                Formation::Square => {
                    let per_face = cap.div_ceil(4);
                    for face in 0..4 {
                        let lo = face * per_face;
                        let hi = ((face + 1) * per_face).min(cap);
                        if lo >= hi {
                            continue;
                        }
                        let on: Vec<usize> = live.iter().copied().filter(|&k| (lo..hi).contains(&(self.soldiers.slot[k] as usize))).collect();
                        let start = lo + (hi - lo - on.len()) / 2 / ranks * ranks;
                        for (j, &k) in on.iter().enumerate() {
                            put(&mut self.soldiers, &mut taken, k, start + j);
                        }
                    }
                    // Men whose slot was past the last face (after elites
                    // were drawn off) fill the first free slots.
                    for &k in &live {
                        let s = self.soldiers.slot[k] as usize;
                        if s >= cap || !taken[s] {
                            let free = (0..cap).find(|&s| !taken[s]).unwrap_or(s);
                            put(&mut self.soldiers, &mut taken, k, free);
                        }
                    }
                }
            }
        } else {
            for (j, &k) in live.iter().enumerate() {
                put(&mut self.soldiers, &mut taken, k, j);
            }
        }
        // The fallen and the gone keep the slots no one stands in.
        let mut free = (0..taken.len()).filter(|&s| !taken[s]);
        for k in first..first + men {
            if self.soldiers.state[k] != SoldierState::Ok {
                self.soldiers.slot[k] = free.next().unwrap_or(0) as u32;
            }
        }
        self.bns[i].closed = self.bns[i].alive;
    }
}

/// The slots `n` men take when a line closes its ranks: the rear rank
/// steps up into the gaps of the front two, so the line keeps its frontage
/// until the rear rank is spent; then the files close on the centre, two
/// deep. Each rank's men stand in the middle files. In slot order.
fn line_slots(p: &crate::SlotParams, n: usize) -> Vec<usize> {
    let ranks = p.ranks.max(1) as usize;
    let per = p.per_company as usize;
    let files_per_co = per.div_ceil(ranks);
    // Every file of the line, left to right: (first slot, ranks it has).
    let files: Vec<(usize, usize)> = (0..p.companies as usize)
        .flat_map(|co| (0..files_per_co).map(move |f| (co * per + f * ranks, (per - f * ranks).min(ranks))))
        .collect();
    let nf = files.len();
    // Men in each rank.
    let mut count = vec![0usize; ranks];
    let front = ranks.min(2);
    if n >= front * nf {
        let mut left = n;
        for c in count.iter_mut() {
            *c = left.min(nf);
            left -= *c;
        }
    } else {
        let f = n.div_ceil(front);
        count[0] = f;
        if front > 1 {
            count[1] = n - f;
        }
    }
    let mut out = Vec::with_capacity(n);
    // The front rank's files, centred; later ranks centred within them.
    let used = count[0];
    let lo = (nf - used) / 2;
    for (r, &c) in count.iter().enumerate() {
        let start = lo + (used - c.min(used)) / 2;
        for &(s0, depth) in &files[start..start + c.min(used)] {
            if r < depth {
                out.push(s0 + r);
            }
        }
    }
    // Files short of a rank (a company not a whole number of files) leave
    // men over: they take the free slots nearest the centre.
    if out.len() < n {
        let mid = nf as i64 / 2;
        let mut spare: Vec<(i64, usize)> = files
            .iter()
            .enumerate()
            .flat_map(|(i, &(s0, depth))| (0..depth).map(move |r| ((i as i64 - mid).abs() * ranks as i64 + r as i64, s0 + r)))
            .filter(|(_, s)| !out.contains(s))
            .collect();
        spare.sort_unstable();
        out.extend(spare.into_iter().take(n - out.len()).map(|(_, s)| s));
    }
    out.sort_unstable();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_closes_front_first() {
        let p = crate::SlotParams { ranks: 3, companies: 2, per_company: 9, file_w: rl_core::ONE, rank_d: rl_core::ONE, co_gap: rl_core::ONE };
        // 6 files of 3. 15 men: front two ranks full, three in the rear rank.
        let s = line_slots(&p, 15);
        assert_eq!(s.len(), 15);
        let rank = |r: usize| s.iter().filter(|&&x| (x % 9) % 3 == r).count();
        assert_eq!((rank(0), rank(1), rank(2)), (6, 6, 3));
        // 7 men: four files, closed on the centre, two deep.
        let s = line_slots(&p, 7);
        let rank = |r: usize| s.iter().filter(|&&x| (x % 9) % 3 == r).count();
        assert_eq!((rank(0), rank(1), rank(2)), (4, 3, 0));
        let mut d = s.clone();
        d.dedup();
        assert_eq!(d.len(), 7, "slots distinct");
        // Companies of 10 in three ranks: the short files still seat everyone.
        let p = crate::SlotParams { per_company: 10, ..p };
        for n in [1, 7, 15, 19, 20] {
            let mut s = line_slots(&p, n);
            assert_eq!(s.len(), n);
            s.dedup();
            assert_eq!(s.len(), n, "{n} men in distinct slots");
            assert!(s.iter().all(|&x| x < 20));
        }
    }

    #[test]
    fn modes_cycle_and_round_trip() {
        let mut m = FireMode::AtWill;
        for _ in 0..3 {
            assert_eq!(FireMode::from_u8(m as u8), Some(m));
            m = m.next();
        }
        assert_eq!(m, FireMode::AtWill);
        assert_eq!(FireMode::from_u8(9), None);
    }

    #[test]
    fn manual_steps_in_order() {
        let names: Vec<&str> = [0.0, 0.07, 0.15, 0.3, 0.5, 0.75, 0.85, 0.95].iter().map(|&f| Drill::Cycle(f).step_name()).collect();
        assert_eq!(
            names,
            ["fire", "recover", "half-cock and prime", "cast about and load", "draw rammer and ram", "return rammer", "shoulder", "make ready"]
        );
    }
}
