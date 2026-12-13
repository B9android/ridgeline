# Testing Ridgeline: which tests to run when

Long sim runs are the slowest part of working on Ridgeline. A 10-day campaign used to take an hour and the balance suites took 15 minutes or more. This guide says which tests to run for a change, and how to write tests that stay fast. **Rule of thumb: run the smallest tier that covers your change, and never run a long sim run "just in case".**

## The tiers

Times are for 4 cores in release, once built, for the sim crates (`rl_core`, `rl_world`, `rl_rules`, `rl_sim`).

| Tier | Command | Time | Run it |
|---|---|---|---|
| **Fast** | `cargo test-fast` | about 30 s | before every push. CI runs it on every push and PR |
| **Golden only** | `cargo test --release -p rl_sim --test golden` | about 4 s | after any refactor or speed-up, as often as you like |
| **Slow** | `cargo test-slow` | about 2 min | before asking for review when you touched the campaign, the marshal, will or towns |
| **Long** | `cargo test-long`, or one test: `cargo test --release -p rl_sim --test m7_custom -- --ignored a_ten_day` | 10 min to hours | only for the cases in the next table, and only the one test that covers your change |

Before this work the fast tier took about 55 s and the slow tier about 4.5 min. The fast tier now includes the golden tests.

## What to run for a change

| You changed | Run |
|---|---|
| UI, HUD, menus, rendering, sound (`rl_game` only) | fast tier |
| A refactor or speed-up of the sim that should change nothing | golden tests. If they pass, the sim is bit-for-bit what it was. Nothing longer is needed |
| A sim rule: fire, morale, shock, movement, formations, works | fast tier. Then re-bless the golden files (see below) and say why they moved in the PR |
| The campaign, towns, supply, the marshal or the AI | slow tier, then re-bless golden. Run a long test only if your change is *meant* to shift campaign outcomes, and then only the one that covers it |
| Balance: doctrine costs, path strengths, weapon numbers | the one balance suite that measures it (`doctrine_paths_win_in_different_ways`, the M1–M3 exit tests), once, when you think you are done. Iterate on a handful of seeds first (see "Iterating on balance") |
| World generation | fast tier. Golden will move because the islands changed: re-bless |

Long runs are for **milestone exit checks and balance sign-off**, not for catching regressions. The golden hashes catch regressions in seconds.

## Golden hashes

`crates/rl_sim/tests/golden.rs` runs three short scenarios: a column assaulting a line, a doctrine duel, and a campaign up to the first hour of its first battle. It checks the state hash at each checkpoint against `crates/rl_sim/tests/golden/*.txt`.

- **A refactor or speed-up should pass unchanged.** If a checkpoint differs, your change altered the sim. The failure names the first checkpoint that differs, which tells you roughly when.
- **A change meant to alter the sim** moves the hashes. Re-bless and commit the files with the change:

  ```sh
  RIDGELINE_BLESS=1 cargo test --release -p rl_sim --test golden
  ```

  First bump `SIM_VERSION` in `crates/rl_sim/src/save.rs`: saves from the old sim would play out differently, so the game refuses them with a message instead of loading a different battle. The golden check won't re-bless changed hashes until the version is bumped (once per PR is enough).
  Say in the PR why they moved. Two PRs that both re-bless will conflict on these files. That is intended: rebase, re-run with `RIDGELINE_BLESS=1`, and commit.
- They also prove determinism: a twin run that would diverge after hours shows up here as a mismatch at the checkpoint where it happens.

## Helpers for fast tests (`rl_sim::testkit`)

- `testkit::world(seed, size_m)` generates each island once per test binary and shares it.
- `testkit::snapshot("name", || { ...build and run... })` runs an expensive prefix (for example "campaign seed 7 to day 2") once per test binary. Every test that calls it gets an exact clone. Use it when several tests start from the same mid-game state.
- `testkit::par_map(&seeds, |s| ...)` runs independent seeds on every core and returns the results in seed order. Use it for any loop over seeds. `RIDGELINE_THREADS=N` caps the threads.
- `testkit::Tally` and `testkit::wilson` give win-rate intervals, so a many-seed suite can stop as soon as its verdict is certain (for example, stop and fail once a path's win rate is surely above 60%).
- `testkit::golden::check(name, &points)` adds a golden trajectory of your own.

## Writing a new test

1. **Test the rule, not the campaign.** Build the smallest situation that exercises it: one town and one battalion, a duel in contact, a few hours of sim. `scenario::duel`, `guns_vs`, `cavalry_vs`, `doctrine_duel` and `trial::campaign_with` are good starting points. Set positions and state directly instead of marching there.
2. **Start mid-game with a snapshot**, not by re-running from day 0 in every test.
3. **Under 5 s:** a plain `#[test]`. **About a minute:** the slow tier, `#[cfg_attr(not(feature = "slow-tests"), ignore = "slow tier ...")]`. **Many minutes:** `#[ignore = "why it is long"]`. Use `par_map` over seeds inside it.
4. **Determinism:** a golden checkpoint is cheaper than running a long campaign twice. Twin runs belong only in the long tier.

### Iterating on balance

Don't run the 150-duel suite after each tweak. Run a few seeds per pairing from a scratch test or `rl_cli paths`, look at the trend, and run the full suite once at the end. If the full suite fails, it will say which pairing. Then iterate on that pairing alone.

### AI trials

Most of a trial's time is battle days. Quiet days cost about 10 s a week, so a save from before the first battle loads quickly (`scenario::load` replays its log). In tests, use `testkit::snapshot` to share a "day 2" state between tests rather than reaching it in each one. `trial::series` already runs islands in parallel.

## Where a slow run's time goes

```sh
cargo run --release -p rl_sim --features prof --example profile_campaign -- 1809 16
```

This prints, for each simulated hour, the wall time, the steps, the men stepped one by one, the state hash, and why steps were not quiet. It ends with the time spent in each phase of `Sim::step`. The `prof` feature never touches sim state, so hashes are the same with or without it. In December 2026 about 90% of a battle's time was the soldier step (moving each man to his slot), which is why that step was optimised. Battle LOD for calm units out of reach was measured too: those units hold only 1–2% of the men stepped on battle days, so it was not worth the change in results.

## Things that are not tested here

Nothing visual is verified on these machines: there is no GPU, so frame rate, the HUD and the art styles need a run on real hardware (`rl_game --men 20000 --bench 300`, and `tools/shots.sh`).
