# Ridgeline roadmap: depth first

Ridgeline has a lot of systems and not yet one finished experience. From here the work goes **depth first**: take one thin slice of the game to finished, play it, then widen. Nothing new widens the game until the slice before it meets the finished bar.

The full reasoning is in three planning docs: the outside audit, the unified concept and the art direction plan (links in the project). This file is the short version that lives with the code.

## The finished bar

A slice is finished when all of these hold, on more than one seed:

| | |
|---|---|
| **Playable cold** | A new player can start it from the menu and understand what to do without reading the code or this repo. |
| **Readable** | The player can tell what is happening and why: who is winning, why a unit broke, where an order is. |
| **Fair friction** | Delays and fog come from the sim (couriers, sight, smoke), never from bugs or missing UI. |
| **Ends** | It reaches a clear result screen with a reason. |
| **Saves and resumes** | Save, quit, load and get the same hash. |
| **Tested** | Fast-tier tests cover its rules; the golden hashes hold. |
| **Runs** | 60 fps on reference hardware at its largest size. |
| **Looks intended** | No placeholder art or text in the player's path (sound may stay synthesised until slice 4). |

## The slices

| Slice | What it is | Built from |
|---|---|---|
| **1. One battle, finished** | A single battle on one island from deployment to result. The player is the general: sees belief, commands by courier, has a presence. Includes the training ground that teaches it. | M3 command, M8 belief, the training sandbox, the battle HUD, a result screen |
| **2. Three campaign days** | March, supply and one or two battles across three days, with towns that can be taken. Losses carry into the next battle. | M5 and M9 march, M6 towns and supply, M10 campaign screen |
| **3. One whole campaign** | A full campaign on one island, start to capital, with raising, doctrine and an AI marshal that plays to win. | M6, M7, M11 doctrine, the marshal |
| **4. Widen** | More nations, islands, eras of doctrine, the audio overhaul (M17), art passes, then the M12+ roadmap. | The long-term roadmap |

The numbered milestones (M12 to M33) stay as the catalogue of what could be built; each one waits for the slice that needs it.

## Rules for adding things

1. **The feature test.** A new feature must serve a pillar (command through friction, one living island, an army that remembers) *and* the current slice. If it serves a pillar but a later slice, it goes on the list for that slice.
2. **Every pull request names its slice** in its description. "None" is allowed for fixes, tests and docs.
3. **At most two threads build features at once**, and only one at a time changes `rl_sim` behaviour (golden hashes move, and two such branches conflict every time).
4. **Cut inside the slice, not across it.** If a slice is too big, make each part smaller; don't skip a part.
5. **Vocabulary.** The player is *the general*. Orders are *dispatches* once they leave the general. What the player sees of the enemy is *belief*.

## Known first steps (slice 1)

- ~~Decide the command model~~ and ~~show the player headquarters' belief~~: done. Settings, Command chooses "As the general" (default: orders ride, the enemy shown only where the general or men in contact see it, reports as rings), "With the staff" or "All-seeing" (both allow Shift for the general's eye). See `crates/rl_game/src/fog.rs`.
- ~~The general on the field~~: done. Z sends him to a post, X brings him back; men within 300 m take fire better and rally sooner; within 250 m of the enemy he can be wounded or fall (`rl_sim/src/command.rs`, `rl_game/src/general.rs`).
- ~~Earshot~~: the two distances mean different things and are now named so: a general's voice carries 150 m (`command::EARSHOT_M`); within 300 m of a marshal's headquarters an aide carries an order in person (`dispatch::IN_PERSON_M`).
- ~~Battle result screen~~: it existed; it now also says when a general was wounded or fell.
- ~~Save versioning~~: done (`save::SIM_VERSION`, bumped with every golden re-bless).
- The 50-seed M11 balance run: done, and M11 is **not** closed. On main (December 13, 2026): fire 20%, shock 63%, guns 80%, light 24%, horse 62% against the field (target 40-60%); with the general's presence and risk: 24%, 68%, 72%, 30%, 56%. Fire and light also tie on musket share. Balancing the doctrine paths moves to slice 3, where the whole campaign and its doctrine choices are finished.
