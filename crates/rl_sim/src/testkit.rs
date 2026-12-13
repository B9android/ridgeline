//! Helpers that keep tests fast. See `docs/TESTING.md` for which tier to
//! run when.
//!
//! - [`world`]: islands generated once per test binary and shared.
//! - [`snapshot`]: a sim run to some point once per test binary; every test
//!   that starts from there gets a clone instead of re-running the prefix.
//! - [`par_map`]: run independent seeds on every core, results in input order.
//! - [`golden`]: hash trajectories checked against files in `tests/golden/`,
//!   so one short run proves the sim still does exactly what it did (and a
//!   speed-up changed nothing), instead of two long runs compared.
//! - [`Tally`]: win counts with Wilson intervals, to stop a many-seed suite
//!   as soon as its verdict is certain.
//!
//! Nothing here touches sim state: using it changes no hash.

use crate::Sim;
use rl_world::{World, WorldParams};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, OnceLock};

/// The island for these parameters, generated once per process.
pub fn world(seed: u64, size_m: i64) -> Arc<World> {
    static CACHE: OnceLock<Mutex<BTreeMap<(u64, i64), Arc<World>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Some(w) = cache.lock().unwrap().get(&(seed, size_m)) {
        return w.clone();
    }
    // Generate outside the lock so other islands are not held up.
    let w = Arc::new(World::generate(WorldParams { seed, size_m, spacing_m: 16 }));
    cache.lock().unwrap().entry((seed, size_m)).or_insert(w).clone()
}

/// A clone of the sim `build` returns, built once per process under `name`.
/// Use it for an expensive prefix several tests share, e.g. "campaign seed 7
/// run to day 2": the first test pays, the rest start there at once.
/// `Sim` clones are exact, so a test starting from a snapshot behaves
/// exactly as if it had run the prefix itself.
pub fn snapshot(name: &str, build: impl FnOnce() -> Sim) -> Sim {
    static CACHE: OnceLock<Mutex<BTreeMap<String, Arc<OnceLock<Sim>>>>> = OnceLock::new();
    let slot = CACHE.get_or_init(Default::default).lock().unwrap().entry(name.to_string()).or_default().clone();
    slot.get_or_init(build).clone()
}

/// Run `sim` until `tick`.
pub fn run_to(sim: &mut Sim, tick: u64) {
    while sim.tick < tick {
        sim.step();
    }
}

/// `f` over `items` on every core; results in the order of `items`.
/// Each item runs alone on a thread, so the results do not depend on how the
/// work is split. `RIDGELINE_THREADS` caps the threads.
pub fn par_map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    let cap = std::env::var("RIDGELINE_THREADS").ok().and_then(|v| v.parse().ok()).unwrap_or(cores);
    let threads = cap.clamp(1, items.len().max(1));
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut out: Vec<Option<R>> = (0..items.len()).map(|_| None).collect();
    let done: Vec<(usize, R)> = std::thread::scope(|sc| {
        let hs: Vec<_> = (0..threads)
            .map(|_| {
                sc.spawn(|| {
                    let mut mine = Vec::new();
                    loop {
                        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        if i >= items.len() {
                            break mine;
                        }
                        mine.push((i, f(&items[i])));
                    }
                })
            })
            .collect();
        hs.into_iter().flat_map(|h| h.join().expect("par_map worker panicked")).collect()
    });
    for (i, r) in done {
        out[i] = Some(r);
    }
    out.into_iter().map(|r| r.expect("every item ran")).collect()
}

/// Golden hash trajectories.
///
/// A golden file holds one `label hash` line per checkpoint. [`golden::check`]
/// compares a run against it and names the first checkpoint that differs.
/// When a change is *meant* to alter the sim, re-bless the files with
/// `RIDGELINE_BLESS=1 cargo test --release -p rl_sim --test golden` and
/// commit them with the change, saying why in the PR.
pub mod golden {
    use std::path::PathBuf;

    fn path(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden").join(format!("{name}.txt"))
    }

    /// Format checkpoints as the file stores them, after the sim version
    /// they were blessed on.
    pub fn to_text(points: &[(String, u64)]) -> String {
        let mut s = format!("sim {}\n", crate::save::SIM_VERSION);
        s.extend(points.iter().map(|(l, h)| format!("{l} {h:016x}\n")));
        s
    }

    /// The sim version a golden file was blessed on (1: before files said).
    fn version(text: &str) -> u32 {
        text.lines().next().and_then(|l| l.strip_prefix("sim ")).and_then(|v| v.parse().ok()).unwrap_or(1)
    }

    /// The checkpoint lines alone.
    fn checkpoints(text: &str) -> Vec<&str> {
        text.lines().filter(|l| !l.starts_with("sim ")).collect()
    }

    /// Check `points` against `tests/golden/<name>.txt`, or write it when
    /// `RIDGELINE_BLESS` is set or the file does not exist yet.
    pub fn check(name: &str, points: &[(String, u64)]) {
        let p = path(name);
        let text = to_text(points);
        let bless = std::env::var_os("RIDGELINE_BLESS").is_some();
        let old = std::fs::read_to_string(&p).ok();
        if bless
            && let Some(old) = &old
            && checkpoints(old) != checkpoints(&text)
            && version(old) == crate::save::SIM_VERSION
        {
            panic!(
                "golden hashes for `{name}` changed, but save::SIM_VERSION is still {}.\n\
                 Bump it (saves from the old sim would play out differently) and re-bless again.",
                crate::save::SIM_VERSION
            );
        }
        if bless || old.is_none() {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, &text).unwrap();
            eprintln!("golden: wrote {}", p.display());
            return;
        }
        let old = old.unwrap();
        if old == text {
            return;
        }
        let first = old.lines().zip(text.lines()).position(|(a, b)| a != b);
        let msg = match first {
            Some(i) => format!(
                "first difference at checkpoint {}: golden `{}`, now `{}`",
                i,
                old.lines().nth(i).unwrap(),
                text.lines().nth(i).unwrap()
            ),
            None => format!("{} checkpoints golden, {} now", old.lines().count(), text.lines().count()),
        };
        panic!(
            "golden hashes for `{name}` changed: {msg}.\n\
             If the sim was meant to change, re-bless: RIDGELINE_BLESS=1 cargo test --release -p rl_sim --test golden\n\
             If it was not (a refactor or a speed-up), this is a bug."
        );
    }
}

/// Wins and losses of one side of a pairing, with a Wilson interval, for
/// stopping a many-seed suite as soon as its verdict is certain.
#[derive(Clone, Copy, Debug, Default)]
pub struct Tally {
    pub wins: u32,
    pub games: u32,
}

impl Tally {
    pub fn add(&mut self, won: bool) {
        self.wins += won as u32;
        self.games += 1;
    }
    pub fn rate(&self) -> f64 {
        self.wins as f64 / self.games.max(1) as f64
    }
    /// 95% Wilson score interval for the win rate.
    pub fn interval(&self) -> (f64, f64) {
        wilson(self.wins, self.games, 1.96)
    }
    /// Is the true rate certainly (95%) above `p`?
    pub fn surely_above(&self, p: f64) -> bool {
        self.games > 0 && self.interval().0 > p
    }
    /// Is the true rate certainly (95%) below `p`?
    pub fn surely_below(&self, p: f64) -> bool {
        self.games > 0 && self.interval().1 < p
    }
}

/// Wilson score interval for `k` successes in `n` trials at `z`.
pub fn wilson(k: u32, n: u32, z: f64) -> (f64, f64) {
    if n == 0 {
        return (0.0, 1.0);
    }
    let (k, n) = (k as f64, n as f64);
    let p = k / n;
    let d = 1.0 + z * z / n;
    let c = (p + z * z / (2.0 * n)) / d;
    let h = z * (p * (1.0 - p) / n + z * z / (4.0 * n * n)).sqrt() / d;
    ((c - h).max(0.0), (c + h).min(1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn par_map_keeps_order() {
        let v: Vec<u64> = (0..100).collect();
        assert_eq!(par_map(&v, |x| x * 2), v.iter().map(|x| x * 2).collect::<Vec<_>>());
    }

    #[test]
    fn wilson_brackets_the_rate() {
        let (lo, hi) = wilson(30, 50, 1.96);
        assert!(lo < 0.6 && hi > 0.6 && lo > 0.45 && hi < 0.75, "{lo} {hi}");
        let mut t = Tally::default();
        (0..40).for_each(|i| t.add(i % 10 != 0));
        assert!(t.surely_above(0.6));
    }
}
