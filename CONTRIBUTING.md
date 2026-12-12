# Working on Ridgeline

Several threads work on Ridgeline at once (milestones, enemy AI, UI, graphics, art styles, polish, testing). This repo replaces the shared zip and patch files: everything goes through branches and pull requests.

## Branches and pull requests

1. Start from the newest `main`: `git fetch origin main && git switch -c <area>/<short-name> origin/main`. Use the area as the prefix, for example `ai/siege-planning`, `ui/army-sheet`, `graphics/rain`, `milestones/m11`, `art/engraving`, `polish/...`, `test/...`.
2. Keep a branch to one piece of work, and keep it short-lived. Open a pull request into `main` early (as a draft if it is not ready) so the other threads can see what is changing.
3. Before you push, run `cargo test-fast` (under a minute once built). CI runs the same tier on every push and pull request.
4. If `main` moves under you, rebase your own branch onto it (`git rebase origin/main`) and push with `--force-with-lease`. Never rewrite `main` or another thread's branch.
5. Merge with squash once CI is green and the owner has approved. Delete the branch after the merge.
6. When your change touches another area's files (for example the AI changes `rl_sim/src/campaign.rs` that the milestones work also edits), say so in the pull request description so that thread can rebase early.

Long-running work that is not ready for `main` (like the art styles comparison) can live on its own branch, kept rebased on `main`.

## What to work on

The plan is depth first: see [`docs/ROADMAP.md`](docs/ROADMAP.md).

- A new feature must serve a pillar *and* the current slice. Otherwise it goes on the list for its slice.
- Every pull request names its slice (or "none" for fixes, tests and docs). The pull request template asks for it.
- Only one branch at a time changes `rl_sim` behaviour. If yours moves the golden hashes, say why in the pull request.

## Test tiers

**Read [`docs/TESTING.md`](docs/TESTING.md)**: which tier to run for which change, golden hashes (and re-blessing them), snapshots, parallel seeds, and profiling a slow run.

The default suite must stay fast. Tests are in three tiers:

| Command | What runs | Time (4 cores, release) |
|---|---|---|
| `cargo test-fast` | every test that finishes in seconds, including the golden hashes | about 30 s once built |
| `cargo test-slow` | adds the slow tier: tests of about a minute each | about 2 min in all |
| `cargo test-long` | only the ignored long sim runs (10-day and 20-day campaigns, 150-duel balance, 60 km month) | up to hours |

The aliases are in `.cargo/config.toml`. To run one long test: `cargo test --release -p rl_sim --test m7_custom -- --ignored a_ten_day`.

**Adding a test.** If it takes more than about 5 s in release, put it in the slow tier:

```rust
#[test]
#[cfg_attr(not(feature = "slow-tests"), ignore = "slow tier, about a minute: run with cargo test-slow")]
fn my_test() { ... }
```

If it takes many minutes (whole campaigns, many-seed balance sweeps), mark it `#[ignore = "why it is long: run with --release -- --ignored"]`. Prefer a short test of the specific rule (one town, one duel in contact, a few hours of sim) over a long run that happens to cover it, and keep long runs for balance and end-to-end checks.

**Don't run the long tier by default.** Run it only when you change balance, the marshal or campaign flow, and then only the test that covers your change.

## CI

`.github/workflows/ci.yml` builds and runs the fast tier on every push and pull request. The build is cached from `main`, so a pull request only compiles what changed. The slow and long tiers run only on request: label a pull request `slow-tests`, or use **Run workflow** in the Actions tab and pick a tier.

## What not to commit

Screenshots, renders, saves, zips and patches stay out of the repo (see `.gitignore`). Attach screenshots to the pull request instead. The fonts under `crates/rl_game/assets` are the exception.
