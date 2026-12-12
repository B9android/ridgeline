//! Wall-clock time spent in each phase of [`crate::Sim::step`], for finding
//! where a slow run goes. Compiled in only with the `prof` feature; it never
//! reads or writes sim state, so turning it on changes no hash.

pub const PHASES: [&str; 18] = [
    "weather", "campaign", "report", "officer", "courier", "dispatch", "custom", "formation", "fire", "shock", "morale",
    "will", "march", "train", "battalion_move", "works", "soldier", "smoke+place",
];

#[cfg(feature = "prof")]
mod imp {
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    pub static NANOS: [AtomicU64; 18] = [const { AtomicU64::new(0) }; 18];
    pub static STEPS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
    pub fn add(i: usize, ns: u64) {
        NANOS[i].fetch_add(ns, Relaxed);
    }
    pub fn step(quiet: bool) {
        STEPS[quiet as usize].fetch_add(1, Relaxed);
    }
    pub fn report() -> String {
        let total: u64 = NANOS.iter().map(|a| a.load(Relaxed)).sum::<u64>().max(1);
        let mut rows: Vec<(u64, &str)> = NANOS.iter().zip(super::PHASES).map(|(a, n)| (a.load(Relaxed), n)).collect();
        rows.sort_by(|a, b| b.0.cmp(&a.0));
        let mut s = format!(
            "steps: {} full, {} quiet; {:.2} s in step()\n",
            STEPS[0].load(Relaxed),
            STEPS[1].load(Relaxed),
            total as f64 / 1e9
        );
        for (ns, n) in rows {
            s += &format!("  {n:<15} {:>8.2} s {:>5.1}%\n", ns as f64 / 1e9, 100.0 * ns as f64 / total as f64);
        }
        s
    }
    pub fn reset() {
        NANOS.iter().chain(STEPS.iter()).for_each(|a| a.store(0, Relaxed));
    }
}

#[cfg(feature = "prof")]
pub use imp::{add, report, reset, step};

#[cfg(not(feature = "prof"))]
#[inline(always)]
pub fn add(_: usize, _: u64) {}
#[cfg(not(feature = "prof"))]
#[inline(always)]
pub fn step(_: bool) {}
#[cfg(not(feature = "prof"))]
pub fn report() -> String {
    "rl_sim built without the `prof` feature".into()
}
#[cfg(not(feature = "prof"))]
pub fn reset() {}

/// Time `$e` into phase `$i` when profiling; just `$e` otherwise.
#[macro_export]
#[doc(hidden)]
macro_rules! phase {
    ($i:expr, $e:expr) => {{
        #[cfg(feature = "prof")]
        let __t = std::time::Instant::now();
        let __r = $e;
        #[cfg(feature = "prof")]
        $crate::prof::add($i, __t.elapsed().as_nanos() as u64);
        __r
    }};
}
