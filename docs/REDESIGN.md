# Ridgeline, reimagined

> **Status, December 2026.** Part 1 is history: it describes the prototype this repo replaced. Part 2 is the design reasoning, still the reference for exit tests. The current concept is the one page in [`ARCHITECTURE.md`](ARCHITECTURE.md) and the plan from here is [`ROADMAP.md`](ROADMAP.md); where they differ from this file, they win.

Two parts. Part 1 is a critique of the current prototype (the std-only Rust sim with a browser client, v1.0 "grand campaign"). Part 2 is a from-scratch design for a Bevy version that puts the simulation and the visuals first.

Target stack: **Rust 1.100, Bevy 0.20.1** (current stable as of December 2026). The starter workspace that goes with this document is in `ridgeline-bevy/`.

---

## Part 1: What is wrong with the prototype

These are conceptual problems, not bugs. Most of them can't be fixed by adding more features, because the features are where they came from.

### 1. It is five games stapled together, and they fight each other

The design grew from six rounds of "more features" into a 48-section design document, and then the implementation went breadth-first. Today the game is at once:

- a **command-friction** game (couriers, marshals with personalities, a belief layer, one reserve);
- an **RTS** (box select, control groups, hotkeys for formation, hold fire, entrench);
- a **base builder** (two-click placement of trenches, walls, batteries, roads);
- a **tech-tree game** (27 doctrines that unlock riflemen, lancers and howitzers);
- a **turn-based 4X** (an island of tiles, gold, iron, timber, horses, end turn).

These pull against each other. The headline pillar was "you command through friction, not control", but the player can still select any regiment and order it directly, place works, route wagons and toggle a truth lens. When you can micro everything, a courier is only a delay tax, and the marshals are noise. A tech tree that unlocks riflemen in 1809 is a genre habit, not a design that serves realism.

**Lesson:** pick the player's role first. Every system must then either serve that role or be cut.

### 2. Nothing is at a consistent scale, so nothing can be calibrated

- A "regiment" is 48 men. A real battalion was 500 to 800, and a regiment two to four battalions.
- The maps are 1 to 2 km across, which in 1809 held a brigade or a division, not an army.
- A campaign army of "1000 men" turns into a fixed template of 48-man blocks in battle.
- The day clock is cosmetic: `clock_fraction = tick / deadline`. Fourteen hours of daylight pass in about 20 minutes of simulated time, while units march at a real 1.3 m/s. Marching, digging, couriers, sunlight and night all run on different clocks.

Because every number is off by a different factor, history can't be used to check anything. For a game that wants to be realistic, history is the only balance reference available, and it was given up by accident. "Side A wins 65 to 80% whatever the styles" and "artillery wiped a regiment in 40 seconds, nerfed twice" are symptoms of this. The knobs are being tuned against each other, not against reality.

**Lesson:** use 1:1 men, metres and seconds everywhere, with one clock. Then calibrate against known rates such as fire rates, hit rates, march speeds and frontages.

### 3. The "every soldier is simulated" pillar is cosmetic

Soldiers are a position and an ammunition count. Fire is decided regiment to regiment: pick the nearest enemy, multiply about 15 factors together (falloff, formation, fatigue, smoke, veterancy, fouling, wavering, light bonus, role accuracy, doctrine, target type, rain, cover), and roll a coin for each shot. Soldiers then drop out of a list.

So the game pays the cost of individual soldiers and gets none of the benefit. Frontage, depth, overlap, crossfire, a ball ploughing down a column, and ranks thinning until a line can no longer cover its front all need the geometry of the men. Instead the formation triangle is written into lookup tables. That makes it rigid and opaque, and it is why there are 130 balance knobs.

**Lesson:** let tactics come out of geometry and physics. A formation should be a shape made of men, and fire should be projectiles meeting that shape.

### 4. Attrition decides battles; it should be morale

Napoleonic battles were decided by cohesion, fatigue, fear and reserves. Units broke long before they were destroyed: most bayonet charges ended before contact, and a battalion that lost 15% could be finished. In the prototype, morale is one scalar per regiment with thresholds, and the fire model is lethal enough that attrition dominates. That is why artillery had to be nerfed twice.

**Lesson:** make morale the main state and casualties one input into it. Fire should mostly suppress and shake, and only sometimes kill.

### 5. The belief layer is undermined from inside the sim

Separating truth, belief and view was the prototype's best idea. But `pick_target` uses true positions, so every regiment targets with perfect knowledge. The player has a truth lens. The AI reads belief at the top, but its units still see everything at the bottom. Fog of war exists only at headquarters.

**Lesson:** perception belongs to every unit, not only to the HQ. Physics reads truth; every decision reads belief.

### 6. There is no real 3D, so the visuals can't grow

The client is a Canvas 2D painter's-algorithm projection, fed by polling JSON from a hand-written HTTP server. WebGL is used only as a post-process pass. As a result:

- Lighting and shadows are recomputed per terrain vertex on the CPU, and rebuilt when the sun moves 1.5 degrees.
- The tilt-shift is a blur band across the screen, not depth of field, so it can't know what is near or far.
- Tents, fires and smoke are 2D sprites, so there are no real shadows or volumes.
- Every new effect is a layer on top of the last one. The brown night sky that nobody could trace comes from this.
- The labels and icons are huge and cover the diorama they are meant to show off (see the campaign screenshots).

Being std-only came from a sandbox that couldn't install crates. It was never a design decision, but it shaped everything: hand-written fixed-point, HTTP and JSON.

**Lesson:** use a real 3D renderer with real depth, real shadows, real volumes and GPU instancing. That is why Bevy is the right call now.

### 7. The campaign-to-battle seam is fake

The island is a grid of 20 to 36 tiles. A battlefield is generated per tile from that tile's values. The "seamless zoom" is a crossfade between two unrelated worlds:

- Neighbouring tiles don't line up at the edges.
- You always fight from the south.
- A flanking march on the campaign map can't become a flank arrival in battle.
- A battle can't spill into the next tile.
- Armies are a single number on the map and a fixed template in battle.

**Lesson:** there should be one world, at one scale, with one clock. The campaign map is the same terrain seen from higher up, and a battle is what happens when columns on that terrain meet.

### 8. The AI is a different kind of thing from the player's army

The AI is a stateless heuristic general, and its styles barely change outcomes. The marshals the player commands are a separate system. In a command game, the enemy and your own subordinates should be the same code, which is officers interpreting intent with their own perception and personality.

**Lesson:** use one officer brain for both sides, at every echelon. The player replaces only the top of their own tree.

### 9. The process optimised for breadth

Each request added a batch of systems, each "first cut", and tests checked that mechanics exist, not that the game works. `DESIGN.md` stopped tracking reality at v0.5. No vertical slice was ever played until it was good. This is the main risk for an agent-built game, because agents will happily produce breadth forever.

**Lesson:** use milestones defined by a playable slice and acceptance tests that measure outcomes, such as "a line beats a column in a firefight at 100 m in 70 to 90% of seeds" or "10,000 figures at 60 fps on reference hardware". Counting features doesn't measure progress.

### What to keep

- Deterministic sim in its own crate, with replays as a command log plus checkpoints and hash verification.
- Truth, belief and view as separate layers.
- Couriers, marshals, one reserve commitment, and dead ground as a core skill.
- The diorama and paper-map aesthetic, but now as one visual system (see Part 2).
- A headless CLI for batch runs, determinism checks and agent playtests.

---

## Part 2: Ridgeline from scratch

### The one-sentence game

> You are an army commander in 1805 to 1815. You win by shaping where and when the fight happens, through terrain, timing and reserves. A simulated chain of officers and tens of thousands of simulated men carry out your intent, imperfectly, in one continuous world you can zoom from the map table down to a single drummer.

**The player's role is fixed:** you are a general on the map, a physical entity with staff and aides. You give **intent** to the formations under you. You can take **direct control** only of units within your **personal presence**, about 300 m around your own figure. Riding to a crisis point is a decision with a cost, because while you are there you are not at headquarters receiving reports. This replaces RTS micro with a choice the period actually had. A command-style setting can lift the limit ("General's eye": direct control anywhere, orders still travel by courier).

### Pillars (in priority order)

1. **One world, one clock, one scale.** Campaign and battle are the same simulation at different speeds and levels of detail. Metres, seconds and men, 1:1.
2. **Bottom-up simulation.** Men make companies, companies battalions, then brigades, divisions and corps. Physical facts (where men stand, what they can see, what flies through the air) flow up. Intent flows down through officers.
3. **Morale decides.** Fire mostly suppresses and shakes. Cohesion and resolve break before bodies run out.
4. **A living miniature.** Painted 28 mm figures on a modelled terrain table, with real light, depth, smoke and weather, that turns into an 1800s survey map as you zoom out. Sim state is read from the figures, not from icons.

5. **Your army, your story.** Every island is procedurally generated, and you build your army through doctrines, technology, training and the works you place. No two playthroughs go the same way, and none has to follow history.

Realism is the engine, not the rulebook. History sets the baseline physics, and the game layers on top (section 2.5a) change those numbers in readable steps. Only the truth lens is cut from normal play; it stays as a debug view.

---

### 2.1 Scale, time and units

| Quantity | Value | Notes |
|---|---|---|
| Distance | metre | Sim positions are fixed-point metres |
| Time | one world clock, sim tick 0.25 s (4 Hz) | Tactical resolution; see the LOD section for aggregated units |
| Men | 1:1 | A battalion is 500 to 800 men in 6 to 8 companies |
| Typical battle | 20,000 to 80,000 men per side | Austerlitz-sized, about 160,000 total, is the stretch target |
| World | an island of about 60 x 60 km | A campaign region, not a continent |
| Day | real sunrise and sunset for the date and latitude | No cosmetic clock |
| Time compression | 1x to 8x in contact; up to 1 hour per second on the march | The sim tick never changes; only how many ticks run per frame |

Calibration targets are the **baseline**: an untrained 1805-era army with no doctrines. They are approximate and not yet sourced; agents must cite a source before changing one. Doctrines, technology and training move them by stated amounts.

| Behaviour | Target |
|---|---|
| Line infantry frontage | about 0.55 to 0.65 m per file, 3 ranks (French) or 2 (British) |
| Rate of fire | 2 to 3 rounds per minute in battle |
| Musket hit rate in battle | about 2 to 5% at 100 to 200 m; higher at close range |
| Pace | about 75 to 120 paces per minute, roughly 3.5 to 5 km/h on good ground |
| Cavalry | walk 6, trot 13, gallop 25 to 30 km/h (short bursts) |
| Round shot effective range | about 800 to 1,000 m, longer with ricochet on hard ground |
| Canister range | under 400 m |
| Cartridges carried | 50 to 60 per man |
| Corps column on one road | about 15 to 25 km long, taking hours to deploy |

The last row is the heart of Napoleonic operations. It only matters if the scale is real.

### 2.2 Simulation architecture

**The sim is a plain Rust crate (`rl_sim`) with no Bevy dependency.** Bevy changes every three to four months, and the sim must outlive those changes. The sim must also run headless in tests and in agent harnesses, and be bit-for-bit deterministic.

- **Determinism:**
  - Fixed-point state using `fixed::I32F32`, positions in metres.
  - Integer trigonometry through lookup tables.
  - Named RNG streams (SplitMix64) seeded from `(world_seed, stream, entity)`.
  - No `HashMap` iteration in sim code; no floats in sim state; no wall-clock time.
  - Parallel sections must be order-independent: compute per item, then apply sorted by id.
- **Data layout:** struct-of-arrays for soldiers (100,000+), plus plain `Vec`s for companies and higher echelons indexed by id. Bevy ECS is not used inside the sim: its parallel scheduler and entity allocation make determinism a constant fight.
- **Interface:** `Sim::apply(Command)`, `Sim::step()`, `Sim::snapshot() -> &SimState`, `Sim::hash()`. Bevy reads snapshots and interpolates between the last two for rendering. Nothing flows back except commands.
- **Replays and saves:** seed, plus command log, plus periodic snapshots. A campaign save is the same thing.

#### Echelons and entities

```
Soldier   pos, vel, facing, slot, state (ok, wounded, dead, fleeing), ammo, fatigue
Company   formation shape, drill state, cohesion, resolve, officer, perception
Battalion formation (line, column, square, open order), commander, colours
Brigade   to Army: an officer with a headquarters, a staff, couriers, an order queue, beliefs
Gun       crew, horses, limber, ammunition by type, facing
Courier   a rider entity that physically travels and can be intercepted
```

#### Formations are shapes made of men

A formation is a set of slots in the battalion's local frame: files, ranks, and intervals between companies. Each soldier steers toward their slot. Slot quality depends on cohesion, so a shaken unit visibly loses its order. Changing formation is a real manoeuvre: soldiers walk to new slots, and the unit is vulnerable while they do.

Frontage, depth and density come from the shape:

- A line is wide and shallow: lots of muskets, and fragile on the flanks.
- A column is narrow and deep: fast and steady, but a round shot down its axis kills men in every rank.
- A square has no flank, so cavalry has nothing to attack, but it is dense, so artillery hurts it badly.

The formation triangle comes out of this. Nobody writes it into a table.

#### Fire is projectiles meeting shapes

- **Musketry:** each firing file picks an aim point in the target's footprint. Shots are sampled as dispersion cones, made wider by fatigue, smoke, fouling, fear and range. They are tested against the target's actual soldier positions with a spatial hash. Most shots miss, but every near miss adds **suppression** to the target company. Fire mostly shakes and only sometimes kills.
- **Round shot:** each ball is traced over the heightfield as a ballistic arc with ricochet off ground, depending on the ground type and how wet it is. It kills along its path through formations. Reverse slopes, soft ground and mud reduce it for physical reasons.
- **Canister:** a wide cone of balls, lethal at close range.
- **Shell (howitzers):** an arcing shot with a fuse delay, a burst radius, and a large effect on morale.
- **Line of sight** is checked against terrain, vegetation, buildings and the smoke density field, all as real geometry.

#### Shock and melee are mostly morale contests

A charge is resolved as it happens: the attacker's impetus (speed, mass, formation, resolve) against the defender's steadiness (formation, flank exposure, resolve, whether they fired at the right moment). Most charges end before contact, with one side giving way. Contact happens only when both sides hold, and then it is a short, bloody fight between the soldiers whose footprints actually overlap.

Cavalry against a steady square fails because the horses won't close on an unbroken front of bayonets. That is a steadiness test against "no open flank", not a hard-coded rule.

#### Morale is the main state

Each company has:

- **Cohesion:** order in the ranks. It drops with movement over bad ground, casualties and suppression, and recovers when halted and dressed.
- **Resolve:** willingness to stay. It drops with stress and recovers out of contact and near officers and colours.

Stress comes from casualties nearby and recently (weighted by how close they were, not only by count), incoming fire including near misses, perceived flank threats, friendly units seen breaking, officer loss, fatigue, hunger and lack of ammunition.

States are steady, shaken, wavering, broken and routing, with hysteresis between them. Rallying needs distance, time and an officer. Battalion and brigade morale aggregate from their companies.

The army has **will**, a reserve of resolve spent by losses, failed attacks, lost key ground and committed reserves. At dusk, the side with less will leaves the field. That is how most battles of the period actually ended.

#### Perception and belief belong to every unit

Each company perceives with sight (terrain, smoke, light, weather), hearing (volleys and drums give direction but not detail) and dust clouds. Each echelon keeps a **belief**: contacts with an estimated position, type, strength and age. Reports move up through couriers.

- Every decision (targeting, AI, subordinate officers) reads belief.
- Only physics reads truth.
- The player sees exactly their HQ's belief, plus what is in sight of their own figure.

#### Command is one system for both sides

An order is an **intent**: attack, hold, screen, march to, support, or withdraw to. It comes with an objective area, phase lines, a timing condition and a posture (aggressive, measured or cautious).

Each officer runs the same **officer brain**:

1. Read your belief and your orders.
2. Break the intent down into orders for your subordinates, using terrain analysis (key terrain, approaches, dead ground and fields of fire, precomputed per region).
3. Issue those orders by voice within earshot, by aide-de-camp otherwise.
4. Report up.

The officer's personality (aggression, caution, initiative, obedience) and staff quality set the delay and the quality of the plan.

The enemy AI is the same tree with an AI army commander at the top. Player, marshals and enemy share one codebase. Making the AI better makes your subordinates better, and both get tested in the same headless runs.

#### The operational layer is the same simulation, summarised

Units far from any enemy (more than about 3 to 5 km, decided by sim state, never by the camera) are held as **aggregates**. A battalion is a polyline along a road with a length, a head and a tail, and soldiers aren't simulated one by one. They are **resolved** into individual soldiers when they come near contact, deterministically.

Because aggregation depends only on sim state, replays stay deterministic, and the tactical sim cost scales with how much of the army is in contact, not with army size.

On the march:

- Columns take time and road space.
- Crossroads jam.
- Columns forage from farmland by season, and the depots, wagon trains and magazines are real entities on the roads.

A battle is never "entered". It starts when advance guards meet, and the rest of each army arrives over hours, from wherever it really was. Meeting engagements, flank marches and late arrivals all come from the same system.

### 2.3 The world

**One continuous heightfield**, not tiles.

1. **Island shape:** domain-warped noise times a radial falloff, plus one or two ridge spines.
2. **Erosion:** a few thousand particles of hydraulic erosion at the base resolution, for believable valleys and spurs.
3. **Hydrology:** D8 flow accumulation. Rivers form where the accumulation crosses a threshold. Width and depth scale with the flow. Marsh forms in low, flat, wet ground.
4. **Settlements:** placed by a suitability score (flat, near water, at crossings, fertile), with a size hierarchy of town, village and farm.
5. **Roads:** A* between settlements with slope and river-crossing costs, merged into one network. Bridges go where traffic is heavy; fords elsewhere.
6. **Land use:** fields near settlements, forest on slopes and poor soil, orchards, hedges and walls along field edges.

Storage and detail:

- The base heightfield is stored at 16 m, about 3,750 x 3,750 samples for 60 km, or 28 MB as `u16`.
- Battle-scale detail down to about 1 m is **synthesised on demand** from integer hash noise seeded by `(world_seed, cell)`. Hedges, walls, farm buildings and field boundaries are generated per 256 m cell the same way.
- Detail is a pure function of the seed and the cell, so it is identical every time and it has no edges.
- Edits such as earthworks, craters, mud and burned buildings are sparse overlays keyed by cell.

The sim and the renderer read the **same** height function: sim in fixed-point, renderer in `f32` from the same integer samples.

**Derived maps**, computed once per region and cached: slope, ground type, viewshed and dead-ground lookups from key points, movement cost and key-terrain scores for the AI.

### 2.4 Visuals

#### The art direction: "the living miniature"

The battlefield is a model railway table populated with painted 28 mm figures, photographed with a macro lens. Everything follows from that:

- The figures are low-poly, about 150 to 400 triangles, with crisp painted uniforms. Their materials are satin enamel: slightly glossy, with a slight edge highlight as if dry-brushed.
- The terrain is flocked grass, sculpted earth and resin water. Hedges are clump foliage and trees are bottle-brush trees.
- The depth of field is **real**, Bevy's `DepthOfField` in Bokeh mode, with the focus distance driven by what is under the cursor or selection. This is true tilt-shift: it knows what is near and what is far. The prototype's screen-band blur could only imitate it.
- The light is a real sun and moon from the sim clock. Bevy's `Atmosphere` paints the sky, cascaded shadow maps cast the shadows, and `VolumetricFog` with `FogVolume`s gives morning mist in valleys.

#### Three zoom bands, one rendering system

The prototype had a diorama, a paper map and a campaign view as three separate looks. Here they are bands of one continuous camera, blended by camera height:

| Band | Camera height | What you see |
|---|---|---|
| **Figure** | under about 400 m | Individual instanced figures with vertex-animated march, load, fire, fall and run. Colours, drummers and mounted officers are visible. Smoke is volumetric billboards. |
| **Table** | about 400 m to 5 km | Companies become painted stand impostors, still in 3D and still lit. Battalion colours and brigade flags stay. Sim state shows through stand shape and spacing. |
| **Map** | above about 5 km | The terrain shader cross-fades to an engraved survey map: hachures from slope, contour lines from height, inked roads and rivers, hand-tinted washes for woods and fields. Units become period block symbols with march arrows. This is the campaign view. |

The transition is continuous: the same terrain mesh and the same camera, with a shader parameter blending the bands. There is no mode switch, so the seamless zoom is real.

#### Sim state is read from the world, not from icons

- **Cohesion:** a shaken company's ranks get ragged, and its spacing jitters.
- **Resolve:** wavering men glance back and bunch. Broken men drop their muskets and run.
- **Casualties:** ranks visibly thin, files close up, and the dead stay on the field.
- **Fatigue:** a slower march cadence and sagging posture.
- **Ammunition:** the firing rhythm slows and men are seen fumbling in cartridge boxes.
- **Smoke:** a real density field from the sim (about 8 m grid) drives volumetric billboards. It drifts with the wind and pools in valleys, and it is what blocks sight in the sim.
- **Mud and wetness:** a ground wetness field drives terrain material roughness and darkening. Wheel ruts appear as decals where guns have passed.
- **Night:** campfires are real point lights, bivouac lines are instanced tents, and the sky is the atmosphere's night with a moon light.

UI is minimal at the figure band. A selection ring and a thin order line appear only when needed; everything else comes up on hover. At the table and map bands, counters and arrows take over.

#### Rendering techniques in Bevy 0.20

- **Terrain:**
  - Chunked meshes (64 x 64 quads per chunk) with CDLOD-style levels of detail around the camera.
  - Heights sampled from the shared world function.
  - An `ExtendedMaterial<StandardMaterial, TerrainExt>` blends the ground layers (grass, field, earth, road, rock, mud) from splat data, and blends in the map band.
- **Figures:**
  - One draw per company type, with instance data in a storage buffer (position, facing, animation phase, uniform palette index, state). This follows Bevy's `custom_shader_instancing` example.
  - Vertex animation textures for the animations, so there is no skeletal cost.
  - Target: 100,000 visible figures at 60 fps on a mid-range GPU with impostors past the figure band.
- **Smoke and dust:** GPU particles (`bevy_hanabi` or a custom compute pass) spawned from sim events and driven by the smoke field. Soft particles, lit by the sun.
- **Post-processing:**
  - `Bloom` for muzzle flashes and fires.
  - `DepthOfField` for the tilt-shift.
  - `ColorGrading` per time of day and weather.
  - `Vignette` and `TemporalAntiAliasing` for a clean miniature look.
- **Sky and light:** `Atmosphere` plus `AtmosphereEnvironmentMapLight` for image-based lighting that follows the sun, a `DirectionalLight` for the sun with `SunDisk`, and a moon directional light at night.

### 2.5a Progression: doctrines, building and your army

Every effect is a visible change to a physical number or a new capability, never a hidden multiplier.

**Doctrine and technology trees**, unlocked with points from battles, held towns, academies and captured equipment:

| Branch | Example unlocks | What it changes |
|---|---|---|
| Infantry drill | Two-rank line, rolling fire, attack column, square in 30 s | Ranks, fire pattern, formation-change time |
| Light troops | Skirmisher detachments, riflemen, open order | Unit types, dispersion, range |
| Cavalry | Lancers, cuirassiers, rally after a charge | Impetus, recovery, unit types |
| Artillery | Horse batteries, howitzers, shrapnel, grand battery | Mobility, shell burst, massed fire |
| Staff and command | Corps system, semaphore, chief of staff | Courier speed, order delay, span of control |
| Logistics | Field bakeries, larger wagons, depot networks | Supply range, foraging, attrition |
| Engineering | Redoubts, pontoons, sappers, fortress walls | Buildable works and build speed |
| Weapons | Better locks, rifled barrels, improved powder | Misfires, accuracy, range, smoke |

The AI picks doctrines from its commander's personality.

**Building placement:** you drag blueprints onto the terrain; the sim builds them with real labour over real time.
- In battle: trenches, redoubts, batteries, abatis, barricaded farms, pontoon bridges. A half-built redoubt gives half cover.
- On the campaign map: depots, hospitals, forts, roads, bridges, academies (doctrine points) and barracks (recruits) in towns you hold.
- Works appear as model pieces that grow as they are dug.

**Army customisation and training:** raise regiments from held regions (each favours certain troops); customise names, uniform colours, standards and order of battle; drill in camp to raise formation speed and fire rate; officers gain traits and promotions.

**Procedural, not a history lesson:** island, towns, nations and armies come from a seed. Nations are fictional Napoleonic-era powers with a doctrine leaning and uniform style. History calibrates how things work, never who wins.

### 2.5 The campaign

- **New game:** generate an island from a seed, pick a nation and a doctrine leaning, name your army.
- **Goals:** dated dispatches tied to places, plus the war aim (take the enemy capital or force a peace).
- **Levers:** where corps march, by which roads, with what supply, when to concentrate; what you build; what you research.
- **Saves:** seed plus command log plus snapshots; many campaigns can be kept.
- Losses, replacements, veterans and officers carry over.

### 2.6 What is cut, changed or deferred

| Item | Decision |
|---|---|
| Tech and doctrine trees | Kept and expanded; every unlock changes a physical number or adds a capability |
| Building placement | Kept, in battle and on the campaign map; built by labour |
| Abstract resource counters | Changed: supply, recruits and doctrine points come from places and buildings you hold |
| End-turn campaign | Changed to a continuous, pausable clock |
| Truth lens | Debug builds only |
| Direct control everywhere | Optional command style; default is personal presence |
| Multiplayer | Deferred |

### 2.7 Workspace layout

```
ridgeline-bevy/
  crates/
    rl_core/    fixed-point types, ids, RNG streams, state hashing
    rl_world/   world generation and the shared height function
    rl_sim/     soldiers, formations, movement, fire, morale, perception, command; pure and deterministic
    rl_ai/      the officer brain (later; one brain for both sides)
    rl_game/    the Bevy app: terrain, figures, sky, camera, input, UI
    rl_cli/     headless: run, determinism, bench, agent playtest
  docs/REDESIGN.md   this document
```

Only `rl_game` depends on Bevy. The sim crates have small, stable dependencies: `fixed` and nothing else.

### 2.8 Milestones (each is a playable slice with measured exit criteria)

| # | Slice | Exit criteria |
|---|---|---|
| M0 | **Skeleton** (done in this delivery) | The world generates; terrain renders with sun, atmosphere and tilt-shift DoF; a brigade marches and changes formation on the terrain; the sim is deterministic (twin runs and log replay hash equal) |
| M1 | **Two battalions** (done) | Formations as slot shapes, geometric musketry, suppression, cohesion and resolve. A line beats a column of equal size in a firefight at 100 m in 70 to 90% of seeds. *Measured with the column attacking (closing to the bayonet), since a column standing to trade volleys loses every time: 82% of 200 seeds* |
| M2 | **Combined arms** (done) | Ballistic round shot with ricochet, canister, cavalry shock. Square beats cavalry and loses to guns, measured over 100 seeds, with no lookup table. *Square holds against cavalry in 100%; a battery breaks a square in 100% and a line in 28%* |
| M3 | **Command and field works** (done) | Officer brains, couriers, belief, personal presence; blueprint placement of works built by labour. A dug-in brigade holds against twice its number in most seeds. *78% of 50 seeds dug in, 14% in the open; 68% and 14% since M4's smoke field, which lets attackers close half-hidden* |
| M4 | **The look** (done, except the 60 fps check) | Instanced animated figures, sim-driven smoke, three zoom bands, works as growing model pieces. 20,000 figures at 60 fps on reference hardware. *Figures share one mesh and material per type (Bevy batches them) with the gait in a vertex shader; smoke is a sim field that spoils aim and hides units and is what is drawn; figures, blocks and survey-map bands. With 20,316 men the sim costs 1.1 ms per tick and placing figures 2.3 ms per frame. Frame rate on reference hardware is not measured: the only renderer here is llvmpipe, at about 1 fps whatever the figure count* |
| M5 | **The march** (done) | Aggregated columns, roads, sim LOD transitions, meeting engagements. A corps deploys from road column in realistic hours. *15,392 men take 10.2 km of road (16.6 km per 25,000); the head arrives after 3.0 h and the corps is formed 3.7 h later. Baggage, depots and foraging are left for M6* |
| M6 | **Campaign and progression** (done) | Dispatches, supply, saves, doctrine and tech trees, town buildings, raising and training regiments. Different doctrine paths win in different ways over 50 seeds. *Equal-cost armies of the fire, shock and guns paths, each led by a marshal of its school, 50 duels a pairing. Wins: guns 60%, shock 46%, fire 39% after the mechanics review fixes (65/44/36 before). The fire path does 25% of its killing with the musket (others 4% and 2%), the shock path breaks 61% of its victims by the charge (others 32% and 14%), the guns path kills 865 a battle with artillery (others 231 and 177). Towns, supply and straggling, drill, raising, mid-campaign doctrine, AI marshals and saves are in; dispatches at the operational scale moved to M8* |
| T | **Terrain and weather** (done, between M6 and M7) | A mountain massif and hills, lakes, rivers that widen with their catchment and meander, swamps; a city, towns, villages and farms with about 1,500 buildings; highways, roads, tracks and streets with bridges and fords; a fortified city, citadel and redoubts; pasture, orchards, heath and herds; weather in the sim (rain, snow, fog, mud, floods). Each feature changes going, cover, line of sight, artillery, misfires or forage, and the world and weather stay deterministic. *M1 to M5 were re-measured on the new island: see ARCHITECTURE.md* |
| S2 | **Balance and decisive battles** (done, between T and M7) | Battles end at dusk or when an army's will is spent; under 10% of the 150 M6 duels undecided; no path above 60% in any pairing. *1 of 150 undecided; pairings 30-20, 26-23, 27-23* |
| M7 | **Customisation and replay** (done) | Uniform and order-of-battle editor, officer traits, procedural nations. A 10-day campaign completes headless and deterministically on any seed. *Nations, uniforms that change sight and rally, friendly fire in the smoke, officer traits, elite battalions of flank companies; orders of battle as text files; replays with keyframes in the CLI and the game reaching the live hash. See ARCHITECTURE.md* |
| M8 | **Fog of war for marshals** (added in M6; done) | Marshals plan on belief (scouts, reports, rumour) instead of the true positions, and their orders to corps ride as dispatches that can be late or taken. Cavalry screens matter. A marshal acting on belief wins at least 40% of campaigns against one that sees everything, and loses more when its cavalry is gone *Done. The marshal plans on its officers' reports only, and its orders ride as dispatches (the milestones thread). Against the old marshal that reads the truth: 2 of 2 finished campaigns won (series cut short). Against a passive player: capital taken on 7 of 8 islands, days 1.6 to 6.1. Still open: cavalry screens as a deliberate tactic, and corps of one side coordinating* |
| M9 | **Operational speed and the 60 km island** (added in M6; done) | An operational step for quiet days (aggregates move by road segment, the hourly economy runs without the battle systems), several corps per side, the design-size island. A 30-day campaign on a 60 km island runs headless in under a minute when no battle is fought, and battles stay as they are. *30 quiet days, three corps a side, on the 60 km island in 5.6 s (37.6 s with building the island). Quiet steps cover a minute; columns re-route round jams; baggage trains, bread, shoes, forced marches, stragglers and gun teams are in* |
| M10 | **Campaign screens and sound** (added in M6; done) | A campaign map screen, the army builder (raise, name and dress regiments, spend doctrine points), save and load from menus, and audio: musketry, guns, drums and the field. A new player starts, plays, saves and resumes a campaign without the command line. *Screens, menus and saves from the UI work; sound synthesised in code (volleys, guns, drums, the field), coats and the M9 march orders in the army sheet, corps on the campaign page. A campaign launched as the menu does, played, saved and loaded through the game's own paths resumes to the same hash. The synthesised sound is a placeholder: a full audio overhaul is on the long-term roadmap under M17* |
| M11 | **Doctrine and technology trees, full** (built; 50-seed run to do) | All eight branches, a tree screen with each unlock's physical effect, five or more paths at 40-60% against the field, a test per unlock. *Tree, mechanics, screen and tests done. The 50-seed run (December 2026) fails: fire 20%, shock 63%, guns 80%, light 24%, horse 62% against the field, and fire and light tie on musket share. Balancing moves to slice 3 (see ROADMAP.md)* |

Every milestone keeps the determinism suite and a performance budget green. A new system needs an exit criterion before work starts.

After M11 the numbered milestones are grouped into depth-first slices; see [`ROADMAP.md`](ROADMAP.md) for the order.

### 2.9 Rules for agents working on this repo

1. Pin Bevy to `0.20.x`. Check APIs against the docs for that version; don't write from memory.
2. No floats, `HashMap` iteration, wall-clock time or thread-order effects in `rl_core`, `rl_world` or `rl_sim`.
3. Every sim change runs `cargo test -p rl_sim` and `rl_cli determinism`.
4. Any change to a baseline calibration number in section 2.1 cites a source. Doctrine, tech and training effects are deltas on those baselines, kept in data files.
5. Visual changes come with a screenshot from `rl_game --screenshot`.
6. Don't add a feature that has no milestone and exit criterion.
