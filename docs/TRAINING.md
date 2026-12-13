# The training ground: a drill programme for the game's mechanics

Ridgeline's units are not yet soldiers. They walk through lakes and through each other, combat is hard to read, towns do not change hands reliably, and orders feel loose. Fixing all of that inside a full battle is hopeless: too much happens at once to see what broke.

So the units go through a training programme, the way a recruit did: the school of the soldier, then of the company, then of the battalion, then the brigade and the army. Each stage is a small **drill** that tests one mechanic on its own, with **pass criteria** written as automated tests. A stage builds only on stages that already pass. When the programme is done, the same drills become the **tutorial**: the game walks the player from one battalion to a full campaign, through mechanics known to work.

- Sim: `crates/rl_sim/src/training.rs` (the drills, the training dummy, the read-outs)
- Tests: `crates/rl_sim/tests/training.rs` (one test per pass criterion)
- Game: `ridgeline-game --scenario training --drill range`, or **A Single Battle → The training ground** in the menu. A card in the bottom-left corner says what the drill asks and shows a live read-out of what it measures; a red staff marks where to march.

A drill that fails is kept in the tests with its criteria, marked `#[ignore = "known broken (TRAINING.md stage N): ..."]`, so `cargo test --release -p rl_sim --test training -- --include-ignored` always shows what is left. Fixing a mechanic means removing its `ignore`.

## The training ground map

The drills are fought on their own small map, laid by hand (`World::training_ground`, `crates/rl_world/src/training.rs`), so nothing but the mechanic under test is in the way:

- 4 km square, level grass 20 m above the sea (no battle-scale undulations), ringed by a strip of sea and beach
- the parade ground: open grass round the middle
- a round pond, 240 m across, north of the parade ground
- a river 24 m wide, too deep to wade, running north and south along the east side, with a stone bridge carrying a road over it in the south and a shallow ford in the north
- a square wood in the west, a strip of ploughland and one of marsh in the south-west

No towns, no other roads, no hills. The map is fixed, so a saved drill rebuilds it by name (`Save::world` knows the `training` scenario).

## How a drill is built

Sites are found by search, so the drills also build on any generated island (the tests check seed 1809 too): open ground for the parade and the range (`scenario::open_ground`), a pond with firm ground on both shores, a river with a bridge. Every drill uses the undrilled baseline army (no doctrines), so the numbers are the plain rules. The player's units are French and come first.

## Practice tools

A second card on the right of the training ground holds the practice tools:

- **Spawn**: our or enemy foot (a 600-man battalion), horse (4 squadrons of 120) or guns (6), or a row of straw men. Pick one, then click the ground (Shift keeps the tool; right-click stops). Ours face the way the camera looks, theirs face back
- **Time of day**: dawn, morning, noon, dusk, night
- **Weather**: step through clear, cloudy, overcast, rain, storm, snow and fog
- **Refill and rally** the selected units (or all of ours): every man up, full cartridges, steady. **Remove** takes them off the field

Each tool is a logged command (`Command::Practice`), so a drill with tools used still saves and replays to the same hash. The sim refuses them outside the training ground (`Rejection::NotTraining`).

**The training dummy.** On the range the target is a row of straw men: a unit marked as a dummy in `Sim.training`. It carries no cartridges, never wavers, and balls that strike it are counted (`dummy_hits`) instead of felling men. So a battalion can fire all day at the same target, and the range card (rounds fired, hits, hit rate) measures its fire and reload with nothing else changing.

## Part I: the school of the soldier (one battalion)

Figures were measured on island 1809, before the drills moved to their own map; on the training ground map every drill passes or fails the same way.

| Stage | Drill | What it tests | Pass criteria | Status |
|---|---|---|---|---|
| 1 | `parade` | March and halt | A column marches 300 m in under 6 min (1.25 m/s), halts within 3 m of the marker, and every man is within 2 m of his place 30 s later | **Passes**: 260 s |
| 2 | `formations` | Changing formation | Line to square in the drill-book time (45 s, undrilled), at most 6 men out of their places 30 s later; back to line, the same | **Passes** |
| 3 | `range` | Fire and reload | Against the dummy at 100 m for 3 min: the dummy never loses a man or wavers; every musket of the two firing ranks fires 4.5 to 7.5 rounds (25 s reload plus up to 8 s fumbling); hit rate 1 to 15%; the battalion stays steady and whole | **Passes**: at will 2,724 rounds, 3.7% hits |
| 3b | `range`, by volley | Fire control | By battalion volley, at least 4 volleys in 3 min, most of them with 150 or more muskets going off in the same tick | **Passes**: by volley 2,255 rounds, 4.7% hits |
| 4 | `pond` | Water is an obstacle | Ordered to the far side of a pond, the battalion goes round: no man ever stands in a lake, and it arrives within 30 min | **Passes**: the battalion goes round, no man wet (all 600 marched into the lake before `pathing`) |
| 5 | `river` | Bridges and fords | Ordered across a river too deep to wade, the battalion uses the bridge: no man ever stands in deep water, and it arrives within 30 min | **Passes**: the column files over the bridge, no man wet (597 waded before `pathing`) |

## Part II: the school of the battalion (two units)

| Stage | Drill | What it tests | Pass criteria | Status |
|---|---|---|---|---|
| 6 | `passing` | Units do not walk through each other | Two friendly columns swap places head-on: they arrive, and at no moment do more than 10 men of one stand within 0.6 m of a man of the other | **Passes**: no man of one within 0.6 m of the other (was 274); a battalion sent past a halted friend goes round it, and one sent onto its ground halts short |
| 7 | `volley` | The musket duel | Two lines by volley at 150 m: one breaks within 20 min, after at least 20 men have fallen | **Passes**: decided in 206 s |
| 8 | (next) | Legible combat | In the duel, the player can see who is firing, who is being hit and why a unit breaks: muzzle flashes per volley, men falling where the balls land, morale changes in the dispatches. Criteria to write with the read-out: every rout has a logged cause | To do |
| 9 | (next) | Column against line, square against horse | The M1 and M2 exit tests, rebuilt as drills the player can watch (`scenario::duel`, `cavalry_vs`) | To do |

## Part III: the school of the brigade and the army

| Stage | Drill | What it tests | Pass criteria |
|---|---|---|---|
| 10 | Brigade march | Three battalions march in column by road and deploy into line on a marker | Deployed in order, no overlaps, no one in water, within the drill-book time |
| 11 | Orders by courier | A general's orders ride to units out of earshot | Each order arrives, in order, in the time a rider takes; nothing is lost when no enemy is near |
| 12 | Taking a village | A battalion clears a hamlet and holds it | The hamlet's owner changes when the battalion holds the ground and back when it is driven off. This depends on the work in **Add capturable towns and regions**: that thread owns capture; this stage tests it once it lands |
| 13 | The enemy officer | One enemy battalion under an officer's intent (hold, attack) | It holds when outnumbered, falls back when broken, attacks a weaker unit, and never marches into water or through friends |
| 14 | A small battle | The `battle` scenario | Decided before dusk; every rout has a logged cause |
| 15 | A campaign week | A week on a small island | Towns change hands, supply and recruits flow, both marshals act |

## The tutorial

When a stage passes it becomes a lesson. The lesson is the same drill with the card's brief as its instruction and the pass criteria as its objective ("March to the marker and halt dressed": done when the stage 1 criteria hold). The order of the lessons is the order of the stages, so the player meets each mechanic alone before it is combined with the others:

1. One battalion: march, halt, form square, fire (stages 1 to 3)
2. The ground: water, bridges, woods (stages 4 and 5)
3. Two battalions: passing, the musket duel, column and square (stages 6 to 9)
4. A brigade under a general, orders by courier, taking a village (stages 10 to 12)
5. Against an enemy officer, then a small battle (stages 13 and 14)
6. The campaign (stage 15)

What the tutorial still needs beyond the drills: a lesson list in the menu with ticks for lessons passed, an objective check in the client that reads the same criteria as the tests (`rl_sim::training` already has the read-outs: `range_card`, `men_off_slots`, `men_in_deep_water`, `men_overlapping`), and the handbook pages each lesson points to.

## Fix order

1. **Water** (stages 4 and 5): **done** (`rl_sim/src/pathing.rs`). A unit whose straight line crosses deep water plans a route round it by A* over the world grid, keeping 32 m off the water except at bridges and fords, and lines up 40 m either side of a crossing. Men whose place in the formation would be under water close on the centre line (a column files over a bridge), and neither a unit nor a man ever steps from dry ground into deep water. Routing units, charges, road columns and aggregates are not routed; the guards still keep resolved units out of the water.
2. **Overlap** (stage 6): **done** (`rl_sim/src/crowd.rs`). Each formed unit covers a box of ground. A marching unit looks 20 m ahead, and if its box would run into a friend's it takes the oblique step: it keeps its front toward the destination and edges half-left or half-right (or sidesteps outright) until the way is clear. Head-on, both keep to their right. A unit sent onto ground a friend holds halts short of it. A unit that has worked round friends for a full minute without a clear road presses on through (a passage of lines), so nothing can jam for good. Enemies are not obstacles (contact is combat), nor are charges, routing units, road columns or aggregates.
3. **Legible combat** (stage 8).
4. Capture (stage 12), with the capture thread.
