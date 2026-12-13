# Ridgeline

A game about commanding an army you cannot fully see or control. You are one general on a new, procedurally generated island sometime between 1805 and 1815; every soldier is simulated, orders ride by courier, and battles are decided by ground, timing and nerve. It is built in Rust on Bevy.

- **What the game is:** [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md), the concept and the code on one page.
- **What comes next:** [`docs/ROADMAP.md`](docs/ROADMAP.md), depth-first slices and the rules for adding features.
- **What has been built:** [`docs/CHANGELOG.md`](docs/CHANGELOG.md), milestone by milestone.
- **Background:** [`docs/REDESIGN.md`](docs/REDESIGN.md) keeps the original critique and design reasoning; [`docs/ART-STYLES.md`](docs/ART-STYLES.md) the art-style tests.

- **Engine:** Bevy 0.20.1
- **Toolchain:** Rust 1.97.1 or later (built and tested with 1.100.1)

## Run

```sh
cargo run --release -p rl_game                    # the game, from the main menu
cargo run --release -p rl_cli -- world --out map.ppm
cargo run --release -p rl_cli -- run              # headless, prints the state hash
cargo run --release -p rl_cli -- determinism      # twin runs + log replay must match
cargo run --release -p rl_cli -- bench [--men 20000]  # ticks per second; --men: the battle with reserves
cargo run --release -p rl_cli -- duel --assault   # M1: line against an attacking column, 100 seeds
cargo run --release -p rl_cli -- arms             # M2: guns and cavalry against line, column, square
cargo run --release -p rl_cli -- assault          # M3: a brigade attacked by twice its number
cargo run --release -p rl_cli -- march            # M5: a corps marches by road and deploys
cargo run --release -p rl_cli -- meeting          # M5: two corps meet on the road
cargo run --release -p rl_cli -- paths            # M6/S2: the doctrine paths fight to a decision or dusk, 50 seeds a pairing
cargo run --release -p rl_cli -- oob new --out army.oob     # M7: an order of battle for this seed, to edit
cargo run --release -p rl_cli -- oob check army.oob         # M7: validate and describe it
cargo run --release -p rl_cli -- oob fight army.oob --save b.save   # M7: fight it headless
cargo run --release -p rl_cli -- replay b.save    # M7: play a save back with keyframes, scrub, check the hash
cargo run --release -p rl_cli -- campaign --french shock --allied guns --days 7 --save c.save
cargo run --release -p rl_cli -- campaign --load c.save --days 3   # resume a save
cargo run --release -p rl_cli -- campaign --size 61440 --corps 3 --days 30   # M9: the 60 km island, three corps a side
cargo test --release -p rl_sim --test training -- --include-ignored   # the training ground's drills, the known-broken ones too
cargo test-fast       # the default tier: every test that finishes in seconds (under a minute once built)
cargo test-slow       # adds the slow tier: a few campaign and duel tests of about a minute each
cargo test-long       # only the long sim runs: M3 brigade, M5 meeting, S2 150-duel, M7 10-day campaign, M8 island series, M9 60 km month, M11 five-path balance (hours)
```

On Linux, Bevy needs `libasound2-dev`, `libudev-dev`, `libwayland-dev` and `libxkbcommon-dev` to build. The first build of Bevy takes several minutes. See [`CONTRIBUTING.md`](CONTRIBUTING.md) for the branch workflow and the test tiers.

### Game options

| Option | Meaning |
|---|---|
| `--seed N` | World seed (default 1809) |
| `--size M` | Island size in metres (default 12288) |
| `--time H` | Start hour, e.g. `17.5` |
| `--advance S` | Run the sim S seconds before showing it |
| `--cam-dist M` / `--cam-pitch R` / `--cam-yaw R` | Starting camera |
| `--focus N` | Unit the camera starts on (0-3 Allied, 4-9 French; default 5) |
| `--auto` | The French general attacks at once instead of waiting for your orders |
| `--scenario training --drill D` | The training ground (`docs/TRAINING.md`): one drill on its own map, to test one mechanic, with practice tools (spawn units of either side, set the hour and the weather, refill or remove units). `D` is `parade`, `formations`, `range` (a battalion against unkillable training dummies), `pond`, `river`, `passing` or `volley`. Also in the menu under A Single Battle |
| `--scenario march` | Two corps leave towns at either end of the longest road and meet (try `--advance 7200` and x512 speed) |
| `--scenario campaign` | A campaign on the whole island: each side a corps, a home town and a marshal. `--french P --allied P` pick the doctrine paths (`fire`, `shock`, `guns`; default shock against guns); `--play` gives you the French instead of their marshal. Try x2048 speed and the map zoom |
| `--load file` | Resume a saved game (F5 writes `ridgeline.save`) |
| `--men N` | Add reserve battalions behind both lines until N men are on the field (scale test) |
| `--bench N` | Time N frames after a warm-up, print frame, sim and figure costs, and exit |
| `--weather W` | The sky: `clear`, `cloudy`, `overcast`, `rain`, `storm`, `snow`, `fog`, or `changing` (it rolls from the season and changes through the day). Saved with the game |
| `--look x,y` | Start the camera over this world point in metres (e.g. `--look 1280,6912 --cam-dist 900` for the city on seed 1809); `rl_cli world` lists the towns |
| `--menu` | Open at the main menu even with other options (with no options at all the game always does) |
| `--divisions N` | Campaign: divisions in each corps (default 2) |
| `--oob file` | M7: fight the battle an order-of-battle file describes (`rl_cli oob new` writes one to edit) |
| `--replay file` | M7: watch a save as a replay: the free camera, Space and + / - as usual, `[` / `]` jump five minutes back or forward (Shift: half an hour), Home and End; the bar checks the state hash when the replay reaches the end of the save |
| `--script file` | Play from a script of mouse and key input with screenshots, e.g. under `xvfb-run` (see `crates/rl_game/src/playtest.rs`): play-tests of whole interactions without a person at the keys |
| `--screenshot out.png [--frames N]` | Render N frames, save a screenshot and exit (works headless under `xvfb-run` with Mesa's software Vulkan). `tools/shots.sh out_dir` renders the whole visual regression set |
| `--version` | Print the version and git commit and exit. The same text is always shown in the bottom-left corner of the window and in its title bar, so quote it when reporting a bug |

### Controls

| Key | Action |
|---|---|
| WASD or arrows | Pan |
| Q / E | Rotate |
| R / F | Tilt |
| Mouse to a window edge | Pan |
| Mouse wheel | Zoom from 12 m to 30 km (about 25 notches), easing there and toward the ground under the cursor: figures under 600 m, unit blocks above, a hand-drawn survey map from 1.5 km |
| Middle-drag (or Alt + left-drag) | Orbit: across turns, up and down tilts |
| Left-click | Select a French unit; Shift+click adds or removes one; a click on open ground clears. Selected units show a ring and a line to where they are going |
| Left-drag | Box-select every unit of ours inside (Shift adds) |
| Tab | Select the whole army |
| Right-click | March the selected units (the army's foot when nothing is selected) to that point, keeping their places (orders ride by courier unless the general is within earshot). On an enemy unit: the horse charge it and the rest march at it |
| J | Your general attacks the point under the cursor |
| L | Your general holds a line through the cursor and digs in |
| K | The selected horse (or all horse) charge the enemy unit nearest the cursor |
| G | The selected batteries (or all) move up to the cursor |
| M | The selection (or the whole army) marches by road to the cursor and deploys there facing the enemy |
| Shift + any order | "General's eye": the order arrives at once |
| 1 / 2 / 3 | Line, column or square, for the selected foot (or all foot) |
| H | Halt the selection (or all foot) |
| B | Cycle the field works your doctrines unlock; left-click places one facing the enemy and sends the nearest idle selected battalion (or any) to dig it. Works go within 1 km of your troops. Esc cancels. |
| Space | Pause. The top bar's **until news** button runs the clock flat out until the next dispatch (contact, a rout, a town, works finished, a regiment raised, a building done, a doctrine point, the enemy sighted), then pauses to read it |
| + / - | Time compression (x0.25 to x2048). The HUD shows the speed the game is really keeping up; first contact drops it to x4 |
| T | Tilt-shift depth of field on or off |
| Y | Campaign: the doctrine menu. Number keys adopt one; Esc closes |
| U / I / O | Campaign: raise a battalion of foot, a regiment of horse or a battery at your town nearest the cursor that can raise them |
| P | Campaign: the building menu of your town nearest the cursor. Number keys build; Esc closes |
| F5 | Quick save to `ridgeline.save` |
| Esc | With nothing to cancel: the book of orders (save, load a save, settings, the main menu, quit). The clock stops while it is open. The **Orders**, **Army**, **Map** and **Doctrine** tabs in the lower left open the same sheets with the mouse |
| C | Campaign: the map, drawn as an engraved map of about 1810. Click to look there; click a town of ours for its works |
| N | The army: every regiment with strength, quality, morale, supply and whereabouts. Click a name to rename it; click its coat for the next colour; on campaign, set forced march, issue four days' bread, send a train's camp followers away, and raise regiments at a town you choose |
| F9 | Sound off or on (`RIDGELINE_MUTE=1` starts muted) |
| F1 | The keys, on a card |

**Screens and settings.** The HUD is laid out for 1600 × 900 and scales to fit any window (80% at 1280 × 720, 160% at 2560 × 1440), so panels keep their places at every size. **Settings** (on the main menu and in the book of orders) picks the window size or full screen, a size for the papers (smaller, fitted, larger, largest) and tilt-shift focus; they are kept in `settings.txt` beside the saves folder. `--screenshot` and `--bench` always use 1600 × 900.

**Menus and saves.** Started with no options, the game opens at a main menu: continue the last save, begin a campaign (choose the island by number and size with a live survey of it, your school of war and the enemy marshal's, the size of each army and the weather), a single battle, or load a game. Saves from the menus go to the platform's data folder (`~/.local/share/ridgeline/saves` on Linux, `%APPDATA%\Ridgeline\saves` on Windows, `~/Library/Application Support/Ridgeline/saves` on macOS; `RIDGELINE_SAVES` overrides it), with the names you gave regiments beside each save in `<save>.names`. Loading a save or going back to the menu from the field restarts the game with the right options.

A battle ends when an army is broken, and a campaign when a side loses its home town: the game pauses and shows the result and both sides' losses and tally. Space keeps it running. The HUD is a set of paper panels (`crates/rl_game/src/hud/`): a top bar with the hour, time compression (with buttons), both armies' standing strength, wind and smoke, and on campaign the purse; the order of battle (click a row to select, click again to look); a unit card for the selection with clickable order buttons (orders that need a place ask for a click on the ground; right-click or Esc cancels); dispatches (the last ten events) and order slips saying what was sent and what was refused; a survey map (click or drag to look there); tooltips for units, towns and controls; the doctrine tree (Y, also readable in a battle) and a town's works (P) as sheets; a victory or defeat sheet; and the keys on F1. Fonts: IM Fell English SC and EB Garamond (SIL OFL, `crates/rl_game/assets/fonts`).

## Known limits

These are left for the milestones that own them.

- **The player sees the true enemy.** The AI marshal plans only on what its scouts report, but the player's view shows every enemy unit. Showing the player headquarters' belief is the first slice in [`docs/ROADMAP.md`](docs/ROADMAP.md).
- **"General's eye" costs nothing.** Shift makes any order arrive at once; the general's personal presence is not built yet (first slice).
- **Sim changes break old saves.** A save is the command log replayed through the current sim and checked against its hash, so any change to the sim makes older saves fail that check. The format line (`ridgeline-save 1`) says nothing about which sim wrote it.
- **Frame rate is measured on one machine:** 20,000 men at 144 to 156 fps on an RX 9060 XT (December 2026). Screenshots in the repo's tools are made on a software renderer.
- **A beaten army inside a built-up capital can't be dug out.** Houses block sight and fire, and men don't fight in buildings, so a passive army that stays inside its capital is never shot at, and the town can't be besieged while it is there. The AI holds the rest of the island but can't finish the campaign (1 of 8 islands in the trials).
- **The AI's own corps don't coordinate yet.** With several corps a side, each corps' marshal thinks on its own; the first one keeps the purse.
- **Only the French have a player.** In the tactical battle the Allied colonel's cavalry waits in reserve; in a campaign the Allied marshal uses its horse.
- **The duel site is lopsided:** on seed 1809 the open ground chosen for the doctrine duels lets the French guns sweep the Allied approach while the Allied guns can hardly reach. Sides alternate, so the totals are fair, but single duels depend on the side as much as the path.
- **Replays don't scrub back past a raising:** a jump back stops at the first keyframe with the same men on the field (figures are drawn for every man the sim has). Battles scrub freely.
- **A campaign battle is expensive:** every man is simulated while the armies are within reach of each other, so a day with a battle in it takes minutes headless, not seconds. Armies that shadow each other within 400 m without fighting (seen with the classic marshal on the 60 km island) keep the sim at full rate.
- **Quiet minutes move in steps of a minute:** at 1x speed in the game a column on a quiet day moves once a minute; at campaign speeds it is not seen.
- **Trains don't take road space** or file through jams: they follow their corps by road at wagon pace without queuing. Cartridge calibres (mechanic 4) and headquarters on wheels (21) are not in yet.
- **Buildings are cover and sight blockers, not places:** men do not garrison a house or a fort's interior, and a bridge is a road cell, not a narrow defile the sim treats specially.
- **Path balance is from short runs:** in 8 seeds a pairing, fire won 66% against the field and shock 31%, outside the 40-60% target; the 50-seed run has not been done yet.
- **Sound is a placeholder:** the M10 clips are synthesised in code and serve until the audio overhaul planned for M17 (recorded or designed musketry, guns, drums, bugles, horses and crowds, mixed by distance, terrain and weather, with music).
- **Weather is the same everywhere on the island** at a given moment; it does not move in fronts.
- **Smoke is drawn as faceted cloud banks,** one per dense cell, not a volumetric field; it reads well from 100 m up but looks blobby close in.
- **Trees are not cleared by works:** a work placed in a wood sits among the trees.
- **Figures are still ECS entities,** drawn in batches. Placing 20,000 costs about 2.3 ms per frame on the CPU; a custom instance buffer would cut that further if needed. Shadows of marching legs don't swing.
- **Field patchwork is grid-aligned,** and some forest edges are still blocky from very high up.
