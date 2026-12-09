//! M7: replays you can scrub. A replay is a save played back: the scenario
//! rebuilt from its name and arguments, and the player's command log fed in
//! at the ticks it was given. Because the sim is deterministic, the replay
//! reaches the same state hash as the live game.
//!
//! To scrub, the replay keeps a keyframe (a full copy of the sim) every few
//! minutes of game time as it plays. Seeking back restores the nearest
//! keyframe before the target and plays forward from it; seeking forward
//! plays on (or jumps to a later keyframe already made). The sim never
//! needs to run backwards.

use crate::save::Save;
use crate::{Command, Sim, TICKS_PER_SEC};
use rl_world::World;
use std::sync::Arc;

pub struct Replay {
    /// The sim at the replay's current tick.
    pub sim: Sim,
    /// The commands to feed in, with their ticks.
    pub log: Vec<(u64, Command)>,
    /// Where the save ends, and the hash it should reach there.
    pub end: u64,
    pub end_hash: u64,
    /// Keyframes, in tick order, one every `every` ticks.
    frames: Vec<Sim>,
    every: u64,
}

impl Replay {
    /// Rebuild a save's scenario, ready to play from its first tick. A
    /// keyframe is kept every `every_s` seconds of game time.
    pub fn new(world: Arc<World>, save: &Save, every_s: u64) -> Option<Replay> {
        let start = crate::scenario::by_name(world, &save.scenario, &save.args)?;
        Some(Replay::from_start(start, save.log.clone(), save.tick, save.hash, every_s))
    }

    /// A replay of `log` from a scenario already built.
    pub fn from_start(start: Sim, log: Vec<(u64, Command)>, end: u64, end_hash: u64, every_s: u64) -> Replay {
        let every = (every_s.max(1) * TICKS_PER_SEC as u64).max(1);
        Replay { frames: vec![start.clone()], sim: start, log, end, end_hash, every }
    }

    pub fn keyframes(&self) -> usize {
        self.frames.len()
    }

    /// Ticks between keyframes.
    pub fn every_ticks(&self) -> u64 {
        self.every
    }

    /// Does the keyframe a seek to `tick` would restore have `men` soldiers?
    pub fn keyframe_has_men(&self, tick: u64, men: usize) -> bool {
        let mut k = ((tick / self.every) as usize).min(self.frames.len() - 1);
        while k > 0 && self.frames[k].tick > tick {
            k -= 1;
        }
        self.frames[k].soldiers.len() == men
    }

    /// Index of the next command to feed in: every command applied so far
    /// (including any the scenario applied while it was built) is in the
    /// sim's own log, as in [`Sim::replay`].
    fn next_command(&self) -> usize {
        self.sim.log.len().min(self.log.len())
    }

    /// Play one tick: feed in the commands given at this tick, then step.
    pub fn step(&mut self) {
        let mut next = self.next_command();
        while next < self.log.len() && self.log[next].0 == self.sim.tick {
            self.sim.apply(self.log[next].1).expect("logged commands were accepted once");
            next += 1;
        }
        self.sim.step();
        let k = self.sim.tick / self.every;
        // M9: a quiet minute may step past the keyframe's tick; keep the
        // first state at or after it.
        if k as usize == self.frames.len() {
            self.frames.push(self.sim.clone());
        }
    }

    /// Go to `tick`: back to the nearest keyframe at or before it if it lies
    /// behind (or a later keyframe already made lies before it), then play.
    pub fn seek(&mut self, tick: u64) {
        let mut k = ((tick / self.every) as usize).min(self.frames.len() - 1);
        while k > 0 && self.frames[k].tick > tick {
            k -= 1;
        }
        let frame_tick = self.frames[k].tick;
        if tick < self.sim.tick || frame_tick > self.sim.tick {
            self.sim = self.frames[k].clone();
        }
        while self.sim.tick < tick {
            self.step();
        }
    }

    /// Has the replay reached the end of the save, and does it hash the same?
    pub fn at_end(&self) -> bool {
        self.sim.tick >= self.end
    }
    pub fn matches(&self) -> Option<bool> {
        (self.sim.tick == self.end).then(|| self.sim.hash() == self.end_hash)
    }
}
