# Ridgeline: concept and architecture

This is the one-page version of the game and the code. `REDESIGN.md` keeps the long critique, the full design reasoning and the milestone plan; when the two disagree, this file wins.

## The game in one paragraph

Ridgeline is a game about commanding an army you cannot fully see or control. You are one general, on horseback, on a new procedurally generated island each campaign, sometime between 1805 and 1815. Every soldier is simulated and battles are decided by ground, formation, fatigue and morale rather than hit points. Orders ride by courier and arrive late; what you see of the enemy is what your scouts last reported. The theme is friction: the distance between what you order and what happens. History is the influence, not the script: your campaign will not replay 1809.

## Three pillars

Every feature serves at least one of these, or it waits (see [`ROADMAP.md`](ROADMAP.md)).

1. **Command through friction.** You are a person in the battle, not above it. You see belief, not truth; orders take time; your presence steadies men near you. "General's eye" (Shift: orders arrive at once) is a difficulty option, not the way the game is meant to be played.
2. **One living island.** One continuous island, 1 m = 1 m, 1 tick = 0.25 s. The map you march across is the ground you fight on, and terrain, roads, towns and weather change what armies can do.
3. **An army that remembers.** Regiments you raise, name, dress and train carry their losses, experience and doctrine from battle to battle. Doctrines change the rules your men obey, never flat bonuses.

Under all three sit the foundations that make them possible: the deterministic bottom-up sim (soldiers, not unit cards; morale breaks units long before they die), the living-miniature look, and period paper for everything the player reads.

## The core loop

| Layer | What the player does | Where it lives |
|---|---|---|
| Campaign | Explore the island, raise and train regiments, spend doctrine points | (M5) campaign crate |
| Army | Pick a doctrine loadout under a budget; it changes the rules your men obey | `rl_rules` |
| Battle | Set your general's intent, send orders by courier, place blueprints, dig in, fight | `rl_sim` |
| Watch | Follow it as a miniature, from one company to the whole island | `rl_game` |

Doctrines are the arcade layer: each one is data (`Effect::Set`, `Effect::Pct`, `Effect::Unlock`) that edits a `Rules` value. "Two-rank line" really makes the line two ranks deep, so the same men cover half again the frontage. "Sapper companies" really cut dig time by 30%. Nothing is a flat damage bonus.

Field works are the building layer: place a trench, abatis, battery or redoubt as a blueprint, then assign a battalion. Work is man-hours (a 600-man battalion digs a 300 man-hour trench in about half an hour), and a half-built work gives half its cover.

## Architecture

```
rl_core    fixed point, vectors, RNG streams, hashing           (no deps)
rl_rules   doctrines, unlocks, works, loadouts -> Rules         (rl_core)
rl_world   island generation (relief, hydrology, land use, towns,
           roads, bridges, forts, buildings, fauna) and queries
           for height, ground, going, cover and sight          (rl_core)
rl_sim     battle and campaign: soldiers, battalions, works,
           commands, towns, supply, marshals, saves            (rl_core, rl_rules, rl_world)
rl_game    Bevy client: plugins that draw and drive the sim    (all of the above + bevy)
rl_cli     headless runs, determinism check, bench, map export
```

The rule that holds this together: **the sim never depends on Bevy, and the game never mutates the sim except through commands.**

### The world (`rl_world`)

`World::generate(seed, size)` is integer maths only, so the same seed gives the same island on any machine, and the world is part of every replay. The pipeline: shape (island, hills, a mountain massif) → hydrology (priority-flood routing, glacial bowls, lakes, rivers traced and meandered from their sources and carved into the ground) → ground classes → settlements (a city, towns, villages, hamlets) → roads with bridges and fords → land use (town cores, farm rings) → forts → buildings → herds. The ground is a 16 m grid of 19 classes; buildings are oriented rectangles in a 64 m bucket grid; bridges, fords, forts, lakes and rivers are records the renderer and the sim share.

The sim asks the world four things, all deterministic: `going_in(p, conditions)` (pace on this ground in this weather), `cover_percent(p)` (ground, buildings and forts), `sight_blocked(a, b, eye)` (canopy and roofs on the line) and `forage_percent(p)`. `rl_cli world` prints the island and writes a map.

### The sim (`rl_sim`)

- Deterministic: Q32.32 fixed point, seeded RNG streams per subsystem, no floats, no hash-map iteration, no wall clock.
- A battle is `scenario(world) + command log`. `Sim::replay` rebuilds any tick from those two; tests prove twin runs and replays hash equal.
- `Sim::apply(Command) -> Result<(), Rejection>` checks a command, logs it, then executes it. Rejected commands are not logged, so the log is always valid.
- `step()` runs fixed phases in order: the campaign's hourly clock (when the sim is a campaign), reports, officers, couriers, formation changes, fire, shock, morale, road columns and level of detail, battalion movement, works labour, soldier movement, smoke. Each random system draws from its own RNG stream.
- Soldiers are stored structure-of-arrays; battalions, works, officers and couriers are plain `Vec`s; ids are indices.

| Module | What it simulates |
|---|---|
| `formation` | Slot shapes; who can level a musket (front two ranks of a line, the leading division of a column, each square face) |
| `combat` | Musket balls as dispersed rays tested against real soldier positions; suppression, cohesion and resolve; morale states with hysteresis; shock decided by impetus against the bayonets actually facing the attack |
| `artillery` | Round shot traced over the heightfield to first graze, then ricochet hops on hard ground or burial in soft ground, killing every man its path passes through; canister cones |
| `command` | Officer brains (hold or attack intents, personality, staff delay), couriers that ride and can be taken, belief built from delayed reports and line of sight |
| `pathing` | Routes round deep water: A* over the world grid when the straight line is wet, crossing by bridges and fords; men never sent into deep water |
| `crowd` | Friendly units give way: a marching unit takes the oblique step round a friend's ground, keeps right head-on, halts short of a friend on its destination |
| `roads` | The road network as a graph (junctions where roads share a 64 m grid point) and shortest routes |
| `march` | Columns as aggregates on the road (head, tail, road space, queues and jams, filing off, deploying to a spot); the sim's level of detail: resolve men within 3 km of an enemy, fold them away beyond 5 km |
| `campaign` | Towns that change hands by who holds the ground, their hourly recruits and money and daily doctrine points; depots, barracks and academies built over days; supply, foraging, hunger and straggling; drill in camp; raising regiments; doctrine adopted mid-campaign (existing regiments re-form); the AI marshal (one per computer side, of one doctrine path) |
| `save` | Saves as plain text: scenario name and arguments, world seed, tick, state hash and the player's command log. Loading rebuilds the scenario and replays the log |
| `weather` | The sky (clear to storm, snow, fog), temperature from season and hour, mud, lying snow and flooding, on its own RNG stream. Ground state updates every minute, the sky every half hour; `weather=` in the scenario arguments fixes it or lets it change. It feeds the world's going, sight range, misfires, artillery burial and forage |
| `smoke` | Powder smoke on a 16 m integer grid around the battle: shots add to it, the wind (from the seed's weather stream) shifts it a whole cell at a time, it spreads and thins. Smoke on the line between firer and target widens dispersion; smoke on a spotter's line of sight shortens what he can see. The renderer draws the same field |
| `will` | S2: army will for the battle being fought, read from losses, men running and guns lost; a battle begins at the first shot and is decided when an army breaks, its will is spent, or at civil dusk (integer maths from day and latitude) the side with less will leaves the field. Verdicts are kept and hashed |
| `custom` | M7: procedural nations, uniforms (the coat sets sight range against a unit and how fast it rallies), friendly fire in the smoke, officer traits, flank companies drawn into elite battalions. Off in undressed (measurement) sims |
| `oob` | M7: orders of battle as plain-text files: parse with line-numbered errors, write, describe, and build the battle they name |
| `replay` | M7: a save played back with keyframes, so it can be scrubbed; it reaches the live game's hash |
| `operational` | M9: the quiet test and the minute-long step: a step that starts on a whole minute with no smoke, every battalion a column aggregate or out of reach and calm, covers 240 ticks; movement uses `Sim::dtk()`; battle systems are skipped and resolved men are placed in their slots |
| `logistics` | M9: baggage trains as entities following their corps' commanders, bread in the packs, shoes, forced marches, stragglers who fall out and come back, plunder of a taken train, gun teams. Hourly except the trains' movement. Per-battalion state lives beside `bns` and is hashed |
| `marshal` | The AI marshal. `Brain::Grand` plans on belief alone: intelligence kept from its officers' reports, an economy (doctrine, builds, raising), detachments, raids and refits, and operations (relieve, siege the capital, seek battle when 1.4 times as strong, hold a camp otherwise); in battle it bombards, assaults or refuses. `Brain::Classic` is the M6 marshal, which reads the truth, kept to measure against |
| `trial` | Headless campaigns between AIs, or against a passive player, to measure the marshal (`rl_cli trial`) |
| `dispatch` | M8: a marshal's orders beyond earshot ride as dispatches in one to three copies; the first to arrive is obeyed; riders near the enemy can be taken and their papers tell the enemy where the unit was sent |

**A campaign is the same sim, running for weeks.** `Sim.campaign: Option<Campaign>` holds the towns, each side's purse and the marshals. Columns far from the enemy are aggregates (M5), and on a quiet day fire, shock and morale are skipped entirely, so a week with no battle runs in about ten seconds headless. When armies close, men are resolved and the battle is fought by the same systems as any other. The player's campaign orders (`Build`, `Raise`, `Adopt`) are logged commands; a marshal's orders are checked and executed but not logged, like an officer's, so a replay re-derives them.

None of the classic matchups is a table. A line out-shoots a column because more of its men can fire. A square stops cavalry because it shows bayonets on every face, and horses refuse them. Guns punish a square because a ball passes through rank after rank of a dense block. Works help because balls stop in earth and men behind earth feel the fire less.

### The client (`rl_game`)

One `RidgelinePlugin` adds fourteen small plugins. Each owns one concern:

| Plugin | Owns |
|---|---|
| `SimBridgePlugin` | `SimRes`, async world generation, the `Order` message, tick stepping and interpolation |
| `TerrainPlugin` | Terrain in 512 m chunks whose detail (4, 8 or 16 m) follows the camera, rebuilt on the async pool nearest-first and swapped in when ready; trees stream with the chunks within 2.6 km of the focus; lakes, rivers and rapids; highways, roads, tracks and streets laid on bridge decks; trees by ground (orchard rows, swamp alders, conifers with height); `landmarks.rs` builds every building (with doors and windows, some of which light up after dusk), bridge, fort and nearby herd as merged per-chunk meshes. The ground shader (`ground.wesl`) paints furrows and ridge-and-furrow in the fields and cobbles and yards in towns from per-vertex land weights, and turns into the hand-drawn survey map |
| `WaterPlugin` | Sea, lakes and rivers as poured resin (`water.wesl`): colour from the water's depth read off the depth prepass, a wet line at the shore, ripples (stippled in rain), ice in a hard frost; on the map, a blue wash, an inked coast and engraver's water lining |
| `WeatherPlugin` | Rain and snow falling round the camera, haze from the sim's visibility, cloud dimming the sun, and the ground shader's snow cover, snow on the peaks and wet earth (`weather` uniform in `ground.wesl`). `SkyPlugin` grades the picture by the light (warm in a low sun, cool and drained by moonlight, flat under cloud), opens the exposure through twilight, and thins the aerial haze over the map |
| `BandsPlugin` | Zoom bands: figures under 600 m, unit blocks above, the ground blending to a survey map with contour lines from 1.5 km (`ground.wesl`) |
| `UnitsPlugin` | Figures for every soldier, including regiments raised while the game runs; infantry, cavalry, gun crews and guns (with recoil), colour parties, the fallen; blended between ticks. One mesh and one material per figure type, so Bevy draws each type as an instanced batch; the gait runs in `figure.wesl`, keyed by a per-figure `MeshTag` |
| `WorksPlugin` | Earthwork meshes that grow with progress, staked outlines, the build ghost |
| `SkyPlugin` | Atmosphere, sun and moon from the sim clock and latitude, exposure |
| `CameraPlugin` | Orbit rig, tilt-shift depth of field, ground picking, loading screen |
| `InputPlugin` | Keys and mouse to `Order`s: intents, courier orders, charges, build mode; pause and speed |
| `HudPlugin` | Clock, weather, doctrines, strength and morale of every unit, officers' intents, couriers, belief, works; the book of orders (Esc: save, load, leave), the army sheet (N: rename, raise) and the campaign map (C), drawn with the survey as an engraved paper map by `hud/papermap.rs` |
| `OverlayPlugin` | The staff maps (`overlay.rs`): Supply, Ground, Sight, Fire, Hold and Command, one at a time, picked on the strip above the survey map or shown by the action in hand. Each is a texture around the camera, painted off the main thread from a snapshot of the sim and laid into the ground shader (`ground.wesl`), with inked edges; fire arcs, gun reach and charge targets are gizmos. The HUD scales with the window (`hud/scale.rs`) |
| `lore.rs` | Every explanation in the game, written once: tooltips (which open out as the pointer rests), overlay legends and the handbook read the same entries, with numbers taken from the rules |
| `MenuPlugin` | The main menu (`menu.rs`): continue, a new campaign or battle with a live survey of the island, load; it fills `Launch` as the command line would. `saves.rs` lists saves and restarts the game to load one or return to the menu |
| `EffectsPlugin` | Muzzle puffs where men actually fired; cloud banks drawn from the sim's smoke field; couriers riding between officers and units |
| `TownsPlugin` | Campaign towns: a banner in the holder's colours and a marker per building, growing with the camera distance |
| `CapturePlugin` | `--screenshot` for docs and visual regression; `--bench N` frame timings |
| `CommandUiPlugin` | Unit selection, rings and order lines (gizmos), the event log and auto-slow on first contact, the end of a battle or campaign with its tally, the doctrine and building menus |

**States.** `AppState::Menu` is the main menu, entered when the game starts with no options. `AppState::Loading` generates the island and scenario on the async compute pool and shows a loading line; `AppState::Battle` spawns the scene on entry. The campaign map, army sheet and book of orders are sheets over the field, not states: the clock stops while one is open.

**Frame order.** Every battle frame runs four chained system sets:

```
Input  ->  Sim  ->  Sync  ->  Present
keys,      apply    figures,   sun, camera,
mouse      orders,  works,     HUD, capture
-> Order   step     ghost
```

**Orders.** Input, AI and scripts write `Order` messages; they never touch `Sim`. The bridge applies them in order at the next tick boundary. `Order::Sim(Command)` passes straight through; compound orders such as `BuildAndDig` expand into commands there, so a dig is issued only once its placement has succeeded. Only commands reach the sim log, so multiplayer lockstep and replays need nothing extra.

**Stepping.** An accumulator runs whole ticks at the chosen time compression, at most 400 per frame, so a slow frame never spirals. The previous tick's positions are kept and figures blend between them, so 4 Hz looks smooth at any frame rate.

**Coordinates.** World metres (x east, y north) map to render space as `(x - ox, h, -(y - oy))` around an origin at the battle, keeping `f32` precise where the figures are. Sim and renderer read heights from the same `World` function; a test checks they agree.

### Adding things

- **A doctrine:** add an entry to `DOCTRINES` in `rl_rules`. If it needs a new rule, add a field to `Rules` and read it in the sim. No client change.
- **A field work:** add a `WorkKind` with man-hours, cover and footprint in `rl_rules`; add its mesh in `works.rs`.
- **A sim system (fire, morale, couriers):** a new phase in `Sim::step`, its own RNG stream, state included in `Sim::hash`, and a determinism test.
- **A screen:** a new `AppState` and a plugin whose systems run in that state.

### Milestone results (measured)

| Milestone | Exit test | Result |
|---|---|---|
| M1 | A line beats an equal column attacking it from 100 m in 70 to 90% of seeds | 81% of 200 seeds after the terrain overhaul (82% before); musket hit rate 2 to 5% at 100 to 200 m |
| M2 | A square beats cavalry and loses to guns, over 100 seeds, with no lookup table | After the terrain overhaul: square holds against cavalry in 98%, a line and a column in 0%; a battery at 500 m breaks a square, a column and a line in 100% of seeds, killing 3.6 men per ball in a square, 4.6 in a column and 2.2 in a line. Before it, on a different site, a line lost only 0.45 men per ball and broke in 28%: that site's rise sheltered the line (the old code on other hard sites gave 2.1 to 2.3), so the test now asks for a square to lose at least 1.5 times a line's men per ball |
| M3 | A dug-in brigade holds against twice its number in most seeds | Holds in 82% of 50 seeds dug in, and in 22% in the open, on the new island's site (68% and 14% before the terrain overhaul; 78% dug in before M4's smoke field) |
| M5 | A corps deploys from road column in realistic hours | A corps of 15,392 men takes 10.2 km of road (16.6 km scaled to 25,000 men, before baggage; history says 15 to 25 km). On the new island the longest road is 18.5 km and climbs and crosses rivers: the head arrives after 5.7 h and the last unit is formed 3.5 h later (3.0 h and 3.7 h on the old island's road). Two corps meeting on the road resolve their advance guards after about 3 h and are fighting within the hour after |
| M6 | Different doctrine paths win in different ways over 50 seeds | 150 duels, 50 per pairing, sides alternating; equal-cost armies built and led by each path's marshal. Wins on the new island: guns 54%, shock 34%, fire 31%, with 31 of 150 drawn at the 90-minute limit, since woods, houses and orchards give cover and block sight (60/46/39 on the old island after the mechanics review; 65/44/36 before it). Each wins its own way: the fire path does 51% of its killing with the musket (shock 29%, guns 13%); the shock path breaks 76% of the battalions it breaks by the charge (fire 43%, guns 35%); the guns path kills 346 men a battle with artillery (fire 118, shock 81). A campaign runs (4 days on the new island in 47 minutes headless, with battles): towns change hands, regiments are raised, doctrine adopted, a beaten army falls back; a save replays to the same hash |
| S2 | Battles end at dusk or when an army's will is spent; under 10% of the 150 M6 duels undecided; no path above 60% in any pairing; each still wins its own way | 1 of 150 undecided (31 before). Fire vs shock 30-20 (28-22 after the enemy-AI change to officers' lines; the rest unchanged), fire vs guns 26-23, shock vs guns 27-23. Fire does 88% of its killing with the musket (shock 45%, guns 17%); shock breaks 69% of its victims by the charge (fire 39%, guns 40%); guns kill 257 a battle with artillery (fire 33, shock 57). `rl_cli paths`, 16 minutes on 4 cores |
| M7 | Uniform and order-of-battle editor, officer traits, procedural nations; a 10-day campaign headless and deterministic on any seed; a save plays back as a replay with a free camera and scrubbing, reaching the live hash | Nations, uniforms with sight and rally effects, friendly fire, six officer traits, elite battalions, orders of battle as edited text files (`rl_cli oob`, `rl_game --oob`) and replays (`rl_cli replay`, `rl_game --replay`) that reach the saved hash after scrubbing back and forth. The editor is the text file plus `oob check`; the in-game army builder is M10. 10-day campaigns on the M9 code (`rl_cli campaign --divisions 1 --days 10`, shock against fire, 12 km island): seed 1809 ran 10 days in 53 minutes headless (the Allies took 13 towns and raised 17 regiments; the French ended on their home town with 578 men straggled), seed 7 in 61 minutes (two towns each, both sides raised 6 to 8 regiments), seed 424242 in 70 minutes (the Allies took a second town and raised 10 regiments to the French 8). Days with battles run at full detail, which is where the time goes; replays of campaigns reach the same hash in the M7 and M9 tests |
| M8 | Marshals plan on belief, and their orders ride as dispatches; a marshal acting on belief wins at least 40% of campaigns against one that sees everything | Dispatches: see the M8 section in the README. The marshal plans on its officers' reports only (`marshal.rs`). Against the old marshal, which reads the truth, it won 2 of 2 finished campaigns (each by taking the capital in the first day); the 8-island series was cut short. Against a player who does nothing it took the capital on 7 of 8 new islands (days 1.6 to 6.1). `rl_cli trial` |
| M9 | An operational step for quiet days, several corps per side, the design-size island; a 30-day campaign on a 60 km island headless in under a minute when no battle is fought, battles as they were | 30 days, 60 km island (seed 7), three corps a side marching every day: 43,200 steps, all quiet, 5.6 s (37.6 s with island generation; the island alone is about 30 s). A step covers a minute only when nothing can shoot or be shot, so battles still run tick by tick. Also: columns re-route round jams, baggage trains, bread, shoes, forced marches, stragglers, plunder and gun teams (mechanics 11, 12, 34, 54-57) |
| M10 | A campaign map screen, the army builder, save and load from menus, and audio; a new player starts, plays, saves and resumes a campaign without the command line | Menus, campaign map, army and doctrine sheets from the UI work; dressing regiments and the M9 march orders added to the army sheet; corps a side on the campaign page; sound synthesised at start-up (`rl_game/src/sound.rs`), driven by the sim's volleys and marching columns and never feeding back. `a_campaign_from_the_menu_saves_and_resumes_exactly` runs the menu's launch, HUD orders, save and load and gets the same hash. Not verified by ear here: this machine has no audio device. The sound is a placeholder until the audio overhaul (roadmap M17) |
| M11 | All eight branches on a tree screen that shows each unlock's physical effect; at least five paths, each winning 40-60% of decisive duels against the field over 50 seeds a pairing and leading on its own measure; a test per unlock | 32 doctrines, every branch filled (Cavalry new). Screens, rifles, horse artillery and the corps system work in the sim; the doctrine sheet prints each effect's numbers before and after. Five paths. Short run, 8 seeds a pairing, sides alternating: horse 44%, light 59%, guns 50%, fire 66%, shock 31% against the field (fire beat shock 7-1 in these seeds, against 30-20 over S2's 50). Each leads its own measure: fire musket share, shock breaks by the charge, guns gun kills, light hits from beyond musket range (5%, others 0), horse breaks by cavalry (1.66 a duel, shock 1.41). The 50-seed run (`five_doctrine_paths_balance_and_each_leads_its_measure`, about an hour) has not been run. `tests/m11_doctrine.rs` checks every doctrine's number, plus one test per new mechanic |
| M4 | 20,000 animated figures at 60 fps on reference hardware | 20,316 men: sim 1.1 ms per tick (900 ticks per second), placing figures 2.3 ms per frame. 60 fps is not verified: this machine only has llvmpipe, which manages about 1 fps with or without the figures |

Reproduce with `rl_cli paths` (M6), `rl_cli campaign`, `rl_cli duel --assault`, `rl_cli arms`, `rl_cli assault` and `rl_cli bench --men 20000`, `rl_cli march`, `rl_cli meeting`; frame timings with `rl_game --men 20000 --bench 60`.

### Tests that keep it stable

- `rl_world`'s terrain tests: the island is deterministic, every feature appears, rivers run downhill, every road crosses a river by a bridge or a ford, buildings stand on dry ground, going falls in mud, snow and flood, and woods and houses block sight and give cover. `rl_sim`'s weather tests: a fixed sky stays fixed, a changing one is deterministic and hashed, rain makes mud and snow lies in winter.
- `rl_core`, `rl_world`, `rl_rules`, `rl_sim`: 74 unit and integration tests (plus 3 slow ones run with `--ignored`), 9 of them for the mechanics review fixes in `tests/review_fixes.rs` (ammunition refills in supply, horse raids but cannot take a town, foot weaker than a garrison cannot take one, drafts refill a battalion with raw men, drill stops at the cap, headquarters forgets old contacts, players cannot order the other side, works go near the side's troops, doctrines that do nothing are not offered), and M6's (a doctrine adopted mid-campaign re-forms existing battalions, raising costs the purse and puts raw men on the map, towns change hands and yield, starving men straggle and leave the field, a saved campaign loads to the same hash, every command survives a save round trip, a duel is deterministic, and the ignored 150-duel doctrine-path test), including twin-run and replay hashes, doctrine effects on formation shape, dig times, the M1 to M3 exit tests (the slow M3 brigade test runs with `--ignored`), M4's smoke tests, and M5's march tests (a corps deploys in realistic hours, columns never overlap on the road, level of detail is deterministic and aggregates are not stepped, columns resolve near the enemy).
- `rl_game`: 6 headless tests: 3 on the bridge (compound orders place then dig, locked builds are refused with nothing dug, orders reach the command log) and 3 on selection (orders go to the selected units of the right arm and never the enemy's, the whole arm when nothing is selected, a click on a block finds its unit).
- `rl_cli determinism` and `bench`: 2,920 soldiers at about 5,800 ticks per second (1,400 times real time) on one core, with fire, morale and command running.
- `--screenshot` renders under `xvfb-run` with software Vulkan, for visual checks in CI. `tools/shots.sh [dir] [filter]` renders the visual regression set: every zoom band, the walled city, a village, a port, the mountains, each weather and dawn, dusk and night.

## What is next

M0 to M10 are done and M11 is built (its 50-seed balance run is still to do). From here the work goes depth first: one battle finished end to end, then three campaign days, then one whole campaign, before anything widens. The slices, the "finished" bar and the rules for adding features are in [`ROADMAP.md`](ROADMAP.md). Exit tests for the numbered milestones stay in `REDESIGN.md`; what each milestone added is in [`CHANGELOG.md`](CHANGELOG.md).

## Open question

Command model. Both modes are in the build: by default orders go through your general's intent and couriers, and holding Shift gives the "General's eye" (orders arrive at once). The recommendation is that couriers and belief are the game and the General's eye becomes a difficulty setting, because friction is the theme; this waits on the owner's decision and is the first thing slice 1 settles.
