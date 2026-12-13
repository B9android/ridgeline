# Ridgeline (Bevy rewrite, M0 to M7, terrain and weather, S2 balance)

A from-scratch restart of Ridgeline, with the simulation and the visuals first. Start with [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md): the concept and the code structure on one page. [`docs/REDESIGN.md`](docs/REDESIGN.md) keeps the long critique, design reasoning and milestone plan.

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

## What the mechanics review changed

A review of M1 to M6 for weak mechanics (fun, clarity, agency, exploits) led to these changes:

- **Ammunition is resupplied.** Units in supply and more than 6 km from the enemy refill pouches and limbers every hour. Before, 50 rounds a man and 120 a gun had to last the whole campaign.
- **Towns fall to sieges, not patrols.** Each town has a garrison (400, 150 or 50 men by rank) that recovers 10 men an hour. Only formed foot and guns stronger than the garrison, alone near the town, can invest it, and it falls after 6, 4 or 2 hours. Horse alone raids instead: the town yields nothing and feeds no one for 24 hours. Before, one regiment of hussars could take six towns in twelve hours.
- **Drafts and a drill cap.** Camp drill brings men up to quality 1.0 (1.1 with camps of instruction) and slows as it nears that. Above it, only battle makes veterans; before, a week in camp made any regiment elite (cap 1.4). A battalion resting in its own town takes in drafts from the recruit pool, 2% of its establishment an hour, which dilutes its quality.
- **Headquarters forgets.** Contacts last seen more than 20 minutes ago are dropped, and units known destroyed are struck off. Only horse reported in the last 5 minutes makes a battalion form square. Before, a ghost of a cavalry regiment could hold a battalion in square for the rest of the battle.
- **The marshal is harder to fool.** He treats a nearby enemy as a battle only when it has at least a quarter of his strength, attacks where the enemy actually stands rather than at his army's centre, marches to relieve a town of his that is besieged or raided, and after 45 minutes of standoff the stronger side attacks. Before, one squadron parked 2.5 km off froze a guns or fire marshal in place.
- **Commands are checked for their side.** `Sim::apply_as(side, cmd)` refuses orders to the other side's units (`NotYours`); the client goes through it. Works must be laid out within 1 km of the side's troops (`TooFar`).
- **Doctrines that do nothing are not offered.** Skirmish screen, rifle companies and horse artillery unlock unit types the sim does not have yet; they stay in the tree as data but cannot be adopted. The shock path takes field bakeries instead of the skirmish screen, and the guns path improved locks instead of horse artillery.
- **Player command in the client:** unit selection, order lines, an event log, auto-slow on contact, the true running speed, an end screen, doctrine and building menus, and refused orders in plain words.

Still open from the review: the player sees the true enemy, while the AI marshal acts only on what his men report (see the enemy AI below); Shift's "General's eye" costs nothing; shock is a single all-or-nothing roll; doctrine points come only with time, not with victories; abatis slow nobody.

## What M0 contains

**`rl_core`:** Q32.32 fixed point (`fixed::I32F32`), 2D vectors, SplitMix64 RNG streams, lattice hash and a state hasher.

**`rl_world`:** one continuous island generated with integer maths only:
- warped fBm, radial falloff and ridge spines;
- priority-flood depression filling, D8 flow accumulation and carved rivers;
- settlements placed by suitability;
- A* roads joined by a minimum spanning tree;
- fields around settlements, forest and marsh.

A single `height_cm_at` function, with battle-scale detail added on demand, serves both the sim (fixed point) and the renderer (`f32`). A test checks that the two agree.

**`rl_rules`:** the doctrine tree as data (13 doctrines across seven branches, with costs and prerequisites), loadout validation against a budget, and field works (trench, abatis, battery, redoubt) with man-hours, cover and footprint.

**`rl_sim`:**
- Battalions made of individual soldiers, stored struct-of-arrays.
- Formations as slot shapes: line, column of divisions and square, with French three-rank and British two-rank practice.
- Marching over the shared height function with ground and slope costs.
- Formation changes as timed manoeuvres.
- Cohesion shown as rank raggedness.
- One world clock with 4 ticks per second.
- Two armies, each with its own doctrine loadout and effective rules.
- Field works placed as blueprints and built by labour in man-hours.
- `apply` returns a `Rejection` (locked, bad ground, not yours...) and only logs accepted commands.
- A canonical hash, and replay from the command log.

**`rl_game`:** nine Bevy plugins under one `RidgelinePlugin`, a `Loading` state that builds the island off the main thread, and an `Order` message bridge (see ARCHITECTURE.md).
- Terrain chunks with distance-based level of detail and skirts, blended diorama ground colours, glossy sea, draped roads, and bottle-brush and blob trees merged per chunk.
- Villages with gabled houses and churches.
- Painted-miniature figures and regimental colours.
- A sun driven by the sim clock, date and latitude, with Bevy's `Atmosphere`, cascaded shadows and a moon at night.
- Real tilt-shift: `DepthOfField` Bokeh focused on the camera target, with the f-number scaled by distance.
- Earthworks that rise as they are dug, staked outlines and a build ghost.
- An RTS camera, right-click orders, build mode and a HUD showing doctrines and works.

## What M1 to M5 add

- **Fire (M1):** every man in the front two ranks reloads on his own clock and fires a ball along a dispersed ray, tested against real soldier positions. Suppression, cohesion and resolve; steady, shaken, wavering and routing with hysteresis; shock decided before contact.
- **Combined arms (M2):** batteries whose round shot is traced over the terrain and ricochets on hard ground, canister, and cavalry that ride round to a target's weakest face and charge.
- **Command (M3):** officers with personalities turn intents into orders; couriers carry them and can be taken; headquarters acts on reports, which arrive late and only from what someone could see.
- **The look (M4):** figures drawn as instanced batches, with marching legs in a vertex shader. Powder smoke is a sim field on a 16 m grid: every shot adds to it, the wind (a breeze from the seed) carries it, it spreads and thins, it spoils aim and hides units from spotters, and the cloud banks on screen are drawn from it. Three zoom bands: figures, unit blocks sized to where the men stand, and a survey map with contour lines.
- **The march (M5):** a road network built from the world's roads, and columns as aggregates: far from the enemy a battalion is a length of road with a head and a tail, its men not stepped one by one. Columns queue behind each other and jam at crossroads, file off at the end of the road and form line at their spot. Men are put back on the ground (strung out along the road behind the head) within 3 km of an enemy and folded away again beyond 5 km, decided by sim state alone. A battle starts when advance guards meet.
- **Graphics pass:** brushed, mottled ground with warm and cool patches; every figure's paint a touch lighter or darker; a gentler tilt-shift that keeps a battalion sharp; an opaque sea without the square seams; and marching columns drawn on the road at every zoom.

## What M6 adds: campaign and progression

- **A longer doctrine tree** (21 doctrines): pas de charge (shock), grand battery and heavy canister (guns), depot network and living off the land (supply), camps of instruction (drill). Doctrine is adopted during a campaign with points; a regiment raised before a drill change re-forms to it at once.
- **Towns** belong to whoever alone has formed troops within 800 m. Each yields recruits and money every hour (a barracks doubles the recruits); doctrine points come in daily, faster with towns and an academy. Buildings cost money and take days: depot, barracks, academy.
- **Supply:** units within 2 km of a town their side holds, or within the supply range (6 km, 9 km with the depot network) of a depot, eat. Others forage what the ground gives (fields best), grow hungry, and past half-starved lose men to straggling: they leave the field entirely. Fed units halted far from the enemy drill: their quality, resolve and order improve.
- **Raising regiments** at a barracks town for recruits and money: raw men (quality 0.6) who need drilling. They appear on the map as figures and blocks while the game runs.
- **A marshal for each computer side**, of one doctrine path: it adopts its path's doctrines, builds, raises the arms its path favours, marches on towns or (if it attacks and is as strong) on the enemy army, fights through its officers when the armies meet, and falls back on a town when half its foot is running. Its orders are sim-internal, so a replay re-derives them.
- **Saves:** a save is the scenario, the world seed and the player's command log, with the state hash; loading replays the log and checks the hash.
- **Kill and rout attribution:** who struck each man (musket, gun) and what broke each battalion (shock, or fire and threat), for both sides.

Measured results for each milestone's exit test are in [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md).

## What S2 adds: army will and decisive battles

Battles now end the way the period's did (`rl_sim/src/will.rs`). Each side has an **army will** for the battle being fought, read from the field: it falls with the men lost since the first shot (x1.5), the men of battalions now running (x1), and the batteries lost (a fifth of the share), and it climbs back as running battalions rally. A battle is decided when an army **breaks** (half its foot running), when its will is **spent** (300 per mille), or at **nightfall**: civil dusk, worked out from the day of the year and the latitude in integer maths, when the side with less will leaves the field. A lull does not end a battle while the armies are within 2 km; it lapses, undecided, only after 30 minutes without a shot with the armies apart. `Sim::will` keeps the battle in progress and every verdict (`history`), and is part of the state hash. The 90-minute draw limit is gone: duels start at 15:00 and are fought to a verdict.

Balance: guns no longer dominates. A careful officer (aggression under 0.5) now advances in line all the way, where a round shot takes two men instead of a file of twelve, rather than in column until 220 m; and the fire path's doctrines are musketry, improved locks, veteran drill and quick step. A bug that gave every battalion that had never fired the "fresh volley" bonus against shock is fixed.

| 150 duels, 50 a pairing | Before (90 min) | After (to dusk) |
|---|---|---|
| Undecided | 31 | 1 |
| Fire vs shock | 20-30* | 30-20 (28-22 with the enemy-AI officers' lines of eight) |
| Fire vs guns | 7-43* | 26-23 |
| Shock vs guns | 27-23* | 27-23 |
| Each path's way | | fire does 88% of its killing with the musket; shock breaks 69% of its victims by the charge; guns kill 257 a battle with artillery |

*Measured with the dusk ending and the old doctrines and tactics, the step before the rebalance.

## What M7 adds: customisation and replay

- **Procedural nations** (`rl_sim/src/custom.rs`): each world seed gives each side a nation with a name, a uniform per arm (coat, facings, trousers, headgear, from a palette of period coats), a doctrine path it leans to, and an officer culture. The two sides' coats are always far enough apart not to be mistaken in clear air. Game scenarios (`battle`, `meeting`, `campaign`, `oob`) are dressed; the measurement scenarios of M1 to M6 are not, so their numbers stand.
- **Colour of the coat** (mechanic 10): sight range against a battalion runs from 80% (rifle green in a wood) to 115% (white on green fields), from the contrast between its coat and the ground behind it (snow counts). Vivid coats rally up to 30% faster, because officers can find their men. `Command::Dress` re-dresses a battalion.
- **Friendly fire in the smoke** (mechanic 9): a battalion with a friend in its arc of fire beyond 120 m, seen through thick smoke, in a coat like the enemy's, may take it for the enemy and fire on it for up to a minute. Hits are counted in `custom.friendly_hits`.
- **Officer traits**: bold (+0.25 aggression), cautious (+0.25 caution, -0.15 aggression), quick (staff time x0.6), plodding (x1.5), steady (his battalions take 15% less stress), inspiring (battalions within 300 m rally 50% faster). Officers draw up to two from their nation's culture.
- **Flank companies as elites** (mechanic 8): `Command::FormElites` draws the flank company of two to six battalions into a combined grenadier battalion: its quality is the best parent's plus 0.2, each parent loses 0.1 quality and a company, and its ranks close up.
- **Orders of battle** (`rl_sim/src/oob.rs`): a plain-text file naming each army, its nation and dress, doctrines, officers with traits and intents, every regiment with size, quality, formation and uniform, and its elites. `rl_cli oob new | check | fight`, and `rl_game --oob file`. Errors name the line. A save of such a battle carries the whole file.
- **Replays** (`rl_sim/src/replay.rs`, `rl_game --replay file`, `rl_cli replay file`): a save played back from its scenario and command log, with a keyframe every few minutes so a jump back restores the nearest keyframe and plays forward. It reaches the live game's hash, checked at the end.
- **A 10-day campaign headless on any seed**: see `docs/ARCHITECTURE.md` for the runs.

## What M8 adds here: orders that ride

The marshal's brain on belief is in the enemy AI section above; this part makes his orders physical (`rl_sim/src/dispatch.rs`). On campaign, an order from the marshal to a unit more than 300 m from his headquarters is written out and carried by a rider at the side's courier speed, slowed by the ground, to wherever the unit now is, and carried out on arrival if it still makes sense. A rider within 400 m of formed enemy troops may be taken (0.4% a second, three times that near horse), and the captured papers put the unit, at the place it was being sent, into the enemy's belief. Orders go in two copies by different lines (mechanic 15, "send it three ways": one to three copies); the first to arrive is obeyed and the rest are dropped. `Sim::dispatch` counts orders delivered, copies taken and the mean delay per side. Duels keep instant orders, since their marshal stands with his army.

## What the enemy AI overhaul adds: a marshal who plays to win

The computer's marshal (`rl_sim/src/marshal.rs`) is rebuilt to take the island from a player who starts equal, and it does so without seeing more than the player's own headquarters could.

- **It plans on belief, not the truth.** Everything it knows of the enemy comes from its officers' reports (sight from its own men, cut by night, weather, smoke and the lie of the ground), kept as intelligence for three days with when and where each body was last seen. A place it has looked at and found empty is struck off. Captured dispatches add to it. The old marshal, which read the enemy's true positions, is kept as `Brain::Classic` to measure against.
- **It builds an economy from day one.** It adopts its path's doctrines (square drill first when it has seen a lot of horse), builds up to three works at once (barracks at home, a depot when its army is out of supply, more barracks when short of men, an academy), and raises every regiment it can afford in its path's mix, with horse always in it.
- **It expands.** Detachments take undefended towns while the main army is far from the enemy (a battalion goes only where it outnumbers the garrison one and a half times); its horse raids the enemy's towns; units out of cartridges go to the nearest safe town to refill and come back.
- **It seeks a decisive battle, on its terms.** It weighs the enemy's strength from what it has seen (infantry 1, horse 1.2, a gun 6, its own men by quality), marches on the enemy army when at least 1.4 times as strong, otherwise holds a camp in close order away from it and builds up. In battle it bombards for half an hour, assaults when at least 1.2 times as strong and keeps going while it is not weaker, refuses battle and falls back below 0.85, and brings every unit within reach onto the field. Battalions out of cartridges go in with the bayonet. A beaten army (half its foot running, or its will spent) falls back on a town.
- **It goes for the capital.** Each side has a home town; taking the enemy's ends the campaign. When the enemy army is gone or beaten, it marches on the capital and besieges it.
- **Its orders ride.** Every order goes through `Sim::order`, so on campaign they travel as dispatches, can be late or be taken, and a replay re-derives them. An order already on its way is not sent again.
- **Measured headless.** `rl_cli trial --a grand --b passive --seeds 8 --days 16` plays campaigns on new islands between AIs (`grand`, `classic`) or against a player who does nothing (`passive`), sides alternating, and prints who took whose capital and when.

| Measured (12 km islands, 2 divisions a side, 16 days at most) | Result |
|---|---|
| Against a player who does nothing, 8 new islands | The AI took the capital on 7 of 8, between day 1.6 and day 6.1 (mean 4.4), holding 5 to 27 towns at the end. On the 8th it held 17 towns and four times the men, but the defender sat inside its built-up capital (see Known limits) |
| Against the old marshal, which sees the truth | The new one won both campaigns that finished, each by taking the capital in the first day while the old marshal marched out and left it bare. The full 8-island series was cut short to save time |
| The doctrine duels (150) | Unchanged: they keep the old marshal, since they measure the paths, and each path still wins its own way |

The passive series ran on the tree before M9's minute-long steps; a spot check on the M9 tree took island 1's capital on day 3.2.

Sim fixes found on the way: the campaign clock passed 24 hours, so after the first day every hour counted as night and sight fell to 250 m; dead battalions kept "routing" off the island until distances overflowed and the sim panicked; and battalions with no cartridges stood 150 m from the enemy for ever. Officers now draw a big line up in rows of eight battalions (a 20-battalion line was 4 km wide), and the fixed-point square root used for every distance is about 2.5 times faster (`isqrt_fx`, bit-identical).

## What M9 adds: operational speed, the 60 km island, the army's tail

- **The operational step** (`rl_sim/src/operational.rs`): on a quiet campaign day one `Sim::step` covers a whole minute. A step is quiet when it starts on a whole minute, no smoke hangs anywhere, and every battalion is either a column aggregate or, if the armies are in sight, steady, not charging, no one has fired for ten minutes and everyone is out of reach (round shot's 1 km, else 400 m, plus a minute's walk). Columns, riders, officers and trains move a minute's way, the ground dries a minute, drill and formation changes count down a minute, and the battle systems are not run; resolved men are set in their places at the end of the minute. The choice depends only on sim state, so replays take the same steps and reach the same hash. Callers that run to a tick use `while sim.tick < t`; the game advances by the clock, not by steps.
- **The 60 km island**: distances past 46 km overflowed fixed point; `V2::len` now measures long vectors in 64 m units and `len_sq` saturates. `--size 61440` builds the design-size island (about 30 s). Range tests use `V2::within` (no square root) and road nodes are found by integer squared distance.
- **Several corps a side** (`scenario::campaign_corps`, `--corps N`, `corps=N` in a save): each corps has its own commander, a marshal of its own that moves only its battalions (`Battalion::corps`), and its own baggage train. Only the first marshal of a side keeps the purse, builds and raises. Orders ride from the commander of the unit's own corps.
- **Columns re-route round jams**: a column whose head has stood blocked for ten minutes looks for another road that avoids the road other columns hold, at most half as long again; the road already marched stays its own (`Sim::rerouted` counts them).
- **Baggage trains as entities** (`rl_sim/src/logistics.rs`): each corps' train follows its commander by road, carrying bread, cartridges and shoes, refilled at its own depots. A battalion within 2.5 km of its train is supplied as if at a depot. **Camp followers** (mechanic 57) slow the train but make its battalions recover faster in camp; `Command::CutFollowers` sends them away. **The baggage temptation** (11): an enemy that reaches an unguarded train takes it, and battalions about it plunder for two hours (they do not march and lose their order) unless an officer is with them or they are veterans.
- **Four days' bread** (55): out of supply, men eat what their packs hold (a day) before hunger starts; `Command::IssueBread` fills them for four days where there is supply.
- **Shoes** (56) wear with the road, about 500 km a pair, faster in mud and on forced marches; barefoot battalions march at 85% and lose men. A train with shoes re-shoes them.
- **The forced march** (54): `Command::ForcedMarch` makes a battalion march half as fast again; 2% an hour fall out on the road and the rest arrive tired.
- **Stragglers come back** (12): men who fell out (forced marches, bare feet) rejoin at about 8% an hour while their battalion is fed and out of reach of the enemy; enemy horse within 3 km sweeps them up instead.
- **Horses make the battery** (34): a battery's teams (8 horses a gun) starve without forage and die about 1% an hour; with fewer than 4 a gun it cannot move. Depots remount it.
- **Exit test**: 30 days on the 60 km island, three corps a side, marching between their towns every day with no battle: 43,200 steps, every one quiet, in 5.6 s (37.6 s including building the island).

## What M10 adds: sound, and the campaign without the command line

Most of M10's screens were built by the UI work: the main menu starts a campaign (island, schools of war, army size, weather), the book of orders saves and loads, the campaign map (C), the army sheet (N) raises regiments, and the doctrine sheet (Y) spends points. This milestone adds what was missing.

- **Sound** (`rl_game/src/sound.rs`), synthesised at start-up with no sound files: a volley (forty muskets over half a second with an echo), a gun (a low thump and a long rumble), drums beating the pas de charge, and the field (wind over grass, birds by day). A battalion or battery that fires is heard from the camera, quieter with distance and late by the speed of sound; at most fourteen shots sound at once, loudest first. Drums beat while our foot advance in column near the camera. The field is softer from high up. Sound never touches the sim. F9 mutes. `RIDGELINE_DUMP_SOUNDS=dir cargo test -p rl_game sound` writes the clips as WAV files.
- **Dressing regiments**: the army sheet shows each regiment's coat; a click dresses it in the next coat of the palette (`Command::Dress`, so it is in the save and changes how far it is seen and how it rallies).
- **The M9 orders in the game**: in the army sheet, forced march on or off and four days' bread for each regiment (with its bread and shoes in the tip), each train's stores, and sending its camp followers away. The campaign page asks how many corps a side (`--corps N` on the command line).
- **Exit test** (`sim_bridge::tests::a_campaign_from_the_menu_saves_and_resumes_exactly`): a campaign launched the way the campaign page launches it (two corps, the player as the French), given the army sheet's orders through the HUD's order path, played three hours, saved as the book of orders saves, and loaded as the menu's Load does, is the same state, and goes on the same.
- `--sheet army|map` opens a sheet at the start, for screenshots.

## What M11 adds: the full doctrine tree

Every one of the eight branches now has doctrines (32 in all), and every doctrine does something in the sim. The doctrine sheet (Y) shows each one's effect as numbers, before and after ("Form square: 45 s -> 29 s").

- **Cavalry** (new branch): *Rally on the trumpet* (a squadron that wins a charge re-forms in 15 s, not 30), *Cuirassiers* (twice the weight in the charge), *Lancers* (a wall of bayonets turns horses away half as often), *Charge at the trot* (squadrons ride to the start line at 5.6 m/s, not 3.5, so fewer are shot to pieces before they get there).
- **Skirmish screens are real** (`light_screen`): beyond musket range, a battalion's light company (a sixth of its men) fires aimed shots, at half the volley's spread, out to 250 m. *Open order* sends two companies. *Rifle companies* give the screen rifles: 300 m, aim twice as tight again, loading 2.4 times slower. Squares have no screen.
- **Horse artillery is real** (`art_horse`): batteries move at 3.5 m/s off the road, not 0.8.
- **The corps system is real** (`staff_corps`): with it, each corps commander sends orders from his own headquarters. Without it, every order rides from the army's headquarters.
- **Staff**: *Chief of staff* (officers turn reports into orders in 60% of the time) and *Semaphore line* (campaign dispatches ride twice as fast).
- **Also new**: *Larger wagons* (trains carry 150%), *Pioneer battalions* (works 20% faster, batteries can be dug) and *Improved powder* (musket range 230 m, a quarter less smoke).
- **Five doctrine paths**: fire, shock and guns, plus **light** (screens and rifles; it stands and bleeds the enemy) and **horse** (cuirassiers, lancers, horse guns; its cavalry rides boldly). The campaign page offers all five. `rl_cli paths --paths fire,light` runs any subset.
- **Tests** (`tests/m11_doctrine.rs`, 3 s): one table checks every doctrine's stated number, and each new mechanic has its own test (screen reach, open order, rifle reach, horse-gun pace, charge odds, re-forming, the trot, staff time, semaphore, the corps HQ, wagons, smoke). The 500-duel balance run is `#[ignore]`d.

## What the terrain overhaul adds

The island is bigger in every feature, and each one changes the fighting, not only the look.

- **Relief:** a mountain massif (up to about 830 m on the default island) with ridged peaks, glacial bowls and foothills, rolling hills across the lowland, rock on steep faces and alpine meadow above the tree line at 520 m. Small islands get hills only.
- **Water:** priority-flood hydrology with real lakes (level, shoreline, outflow), rivers traced from their sources that widen with their catchment (brooks of 4 m to rivers of 90 m), meander on the plains, fall monotonically and run white over rapids. Swamps and fens where the ground is wet, flat and low.
- **Land use:** a city (the best river port, with a cathedral, town hall, street grid and a fortified wall), towns, villages and hamlets with names; farms with a farmhouse, barn and their own fields and track; pasture, orchards, heath and commons around them; herds of cattle, sheep and horses, and deer in the woods.
- **Buildings:** about 1,500 placed one by one along streets and roads on level, dry lots: houses, terraces, townhouses, churches, inns, watermills on the rivers, windmills, warehouses at the ports, barracks and a magazine in the citadel.
- **Roads:** highways between towns, roads, farm tracks and town streets. A road crossing a river gets a stone or timber bridge with a deck above the water, or a ford where a track meets a stream; middling rivers have natural fords as well.
- **Forts:** the city's bastioned wall with gates where the roads enter, a star citadel on the best high ground near it, and earth redoubts covering the bridges over the big rivers.
- **Weather in the sim** (its own RNG stream, part of the state hash): clear, cloudy, overcast, rain, storm, snow and fog, with temperature from the season and the hour. Rain soaks the ground into mud, snow lies and melts, rivers flood their fords.

What it does to the fighting:

| Feature | Effect |
|---|---|
| Going | Each ground has a pace (highway fastest, swamp and alpine slow); mud, snow and a flooded ford slow it further, and guns bog off the highways in deep mud. Lakes, swamps, bridges and fords cannot be dug |
| Cover | Fire into towns, woods, orchards, swamp, rock and behind buildings is stopped more often; forts give the most (citadel 75%, town wall 65%, redoubt 55%) |
| Line of sight | Woods, swamp and orchards block sight past 45 m of canopy; a building whose roof is above the line blocks it. Rain, snow, storm and fog shorten what officers see and how far men will fire |
| Artillery | Balls bury in swamp, marsh, fields and deep mud instead of ricocheting |
| Fire | Rain, storm, snow and fog add misfires |
| Supply | Foraging yields by ground (fields and pasture best); bad weather cuts it |
| Towns | A fortified town needs twice the garrison and twice as long to take |

`rl_cli world` prints all of it (rivers, lakes, bridges, fords, forts, buildings, farms, herds, land cover, each settlement's role) and `--px` sets the map's metres per pixel.

## Known limits

These are left for the milestones that own them.

- **A beaten army inside a built-up capital can't be dug out.** Houses block sight and fire, and men don't fight in buildings, so a passive army that stays inside its capital is never shot at, and the town can't be besieged while it is there. The AI holds the rest of the island but can't finish the campaign (1 of 8 islands in the trials).
- **The AI's own corps don't coordinate yet.** With several corps a side, each corps' marshal thinks on its own; the first one keeps the purse.
- **Only the French have a player.** In the tactical battle the Allied colonel's cavalry waits in reserve; in a campaign the Allied marshal uses its horse.
- **The duel site is lopsided:** on seed 1809 the open ground chosen for the doctrine duels lets the French guns sweep the Allied approach while the Allied guns can hardly reach. Sides alternate, so the totals are fair, but single duels depend on the side as much as the path.
- **Replays don't scrub back past a raising:** a jump back stops at the first keyframe with the same men on the field (figures are drawn for every man the sim has). Battles scrub freely.
- **A campaign battle is expensive:** every man is simulated while the armies are within reach of each other, so a day with a battle in it takes minutes headless, not seconds. Armies that shadow each other within 400 m without fighting (seen with the classic marshal on the 60 km island) keep the sim at full rate.
- **Quiet minutes move in steps of a minute:** at 1x speed in the game a column on a quiet day moves once a minute; at campaign speeds it is not seen.
- **Trains don't take road space** or file through jams: they follow their corps by road at wagon pace without queuing. Cartridge calibres (mechanic 4) and headquarters on wheels (21) are not in yet.
- **Campaign UI is the HUD sheets and keys;** the army-builder and a full campaign map screen are M10.
- **Buildings are cover and sight blockers, not places:** men do not garrison a house or a fort's interior, and a bridge is a road cell, not a narrow defile the sim treats specially.
- **Path balance is from short runs:** in 8 seeds a pairing, fire won 66% against the field and shock 31%, outside the 40-60% target; the 50-seed run has not been done yet.
- **Sound is a placeholder:** the M10 clips are synthesised in code and serve until the audio overhaul planned for M17 (recorded or designed musketry, guns, drums, bugles, horses and crowds, mixed by distance, terrain and weather, with music).
- **Weather is the same everywhere on the island** at a given moment; it does not move in fronts.
- **Smoke is drawn as faceted cloud banks,** one per dense cell, not a volumetric field; it reads well from 100 m up but looks blobby close in.
- **Infantry don't close files:** men who fall leave gaps in the ranks.
- **Trees are not cleared by works:** a work placed in a wood sits among the trees.
- **Figures are still ECS entities,** drawn in batches. Placing 20,000 costs about 2.3 ms per frame on the CPU; a custom instance buffer would cut that further if needed. Shadows of marching legs don't swing.
- **Static terrain level of detail:** it is centred on the battle site; camera-following CDLOD is still to do. Trees only exist within 2.6 km of the battle, which shows as a circle from very high up.
- **Field patchwork is grid-aligned,** and some forest edges are still blocky from very high up.
- **Screenshots were made on a software renderer** (llvmpipe), so frame rate on real hardware hasn't been measured. `--men 20000 --bench 300` measures it.
