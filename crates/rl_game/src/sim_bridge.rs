//! The only place the game touches the sim.
//!
//! - Loading: the world and scenario are built on the async compute pool, so
//!   the window stays responsive; then the app enters `Battle`.
//! - Orders: any system writes an [`Order`] message. Orders are expanded into
//!   sim [`Command`]s and applied at the next tick boundary, in the order
//!   written; rejections are kept for the HUD. Only commands reach the sim,
//!   so the command log alone replays the battle.
//! - Stepping: an accumulator runs whole sim ticks at the chosen time
//!   compression, with a per-frame budget so a slow frame never spirals.
//! - Interpolation: the previous tick's soldier positions are kept so visuals
//!   can blend between ticks ([`SimRes::alpha`]).

use crate::{AppState, GameSet, Launch, Origin};
use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, futures::check_ready};
use rl_core::V2;
use rl_rules::WorkKind;
use rl_sim::{Command, Side, Sim, TICKS_PER_SEC, scenario};

pub struct SimBridgePlugin;

impl Plugin for SimBridgePlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Order>()
            .add_systems(OnEnter(AppState::Loading), start_loading)
            .add_systems(Update, finish_loading.run_if(in_state(AppState::Loading)))
            // M7: a replay steps the sim itself and takes no orders.
            .add_systems(Update, (apply_commands, step_sim).chain().in_set(GameSet::Sim).run_if(not(resource_exists::<crate::replay::ReplayRes>)));
    }
}

/// A request from a player, AI or script. Applied in order at the next tick.
#[derive(Message, Clone, Copy, Debug)]
pub enum Order {
    /// A single sim command.
    Sim(Command),
    /// Place a blueprint and set a battalion to dig it. Expanded here so the
    /// work id is known only once the placement has actually succeeded.
    BuildAndDig { side: Side, kind: WorkKind, pos: V2, facing: V2, bn: u32 },
}

#[derive(Resource)]
pub struct SimRes {
    pub sim: Sim,
    /// Soldier positions before the most recent tick.
    pub prev: Vec<V2>,
    accum: f32,
    /// Sim seconds per real second.
    pub speed: f32,
    pub paused: bool,
    /// Last rejected command, for the HUD.
    pub last_rejection: Option<String>,
    /// Sim seconds actually run per real second, smoothed: the speed the
    /// game keeps up, which a big battle can hold below `speed`.
    pub effective: f32,
    /// What the player is shown, per battalion (see `crate::fog`). Empty
    /// shows everything.
    pub fog: Vec<bool>,
    /// Shift sends orders at once (the general's eye): off when playing as
    /// the general.
    pub generals_eye: bool,
}

impl SimRes {
    /// The player is shown battalion `bn` (their own always).
    pub fn shown(&self, bn: u32) -> bool {
        self.fog.get(bn as usize).copied().unwrap_or(true)
    }
    pub fn new(sim: Sim) -> SimRes {
        SimRes { prev: sim.soldiers.pos.clone(), sim, accum: 0.0, speed: 1.0, paused: false, last_rejection: None, effective: 1.0, fog: Vec::new(), generals_eye: true }
    }
    /// Fraction of the way from the previous tick to the current one.
    pub fn alpha(&self) -> f32 {
        (self.accum * TICKS_PER_SEC as f32).clamp(0.0, 1.0)
    }
    /// Sim seconds since the last whole tick (for smooth sun motion).
    pub fn sub_tick_s(&self) -> f32 {
        self.accum
    }
}

#[derive(Resource)]
struct Loading(Task<(Sim, Option<rl_sim::replay::Replay>)>);

/// The scenario this game was built from, for saves.
#[derive(Resource, Clone, Debug)]
pub struct ScenarioId {
    pub name: String,
    pub args: Vec<String>,
}

/// Write the game to `path`: its scenario, world and command log.
pub fn save_game(s: &SimRes, id: &ScenarioId, path: &str) -> std::io::Result<()> {
    let sim = &s.sim;
    let save = rl_sim::save::Save {
        sim: rl_sim::save::SIM_VERSION,
        scenario: id.name.clone(),
        args: id.args.clone(),
        world_seed: sim.world.params.seed,
        world_size_m: sim.world.params.size_m,
        tick: sim.tick,
        hash: sim.hash(),
        log: sim.log.clone(),
    };
    std::fs::write(path, save.to_text())
}

fn start_loading(mut commands: Commands, launch: Res<Launch>) {
    let launch = launch.clone();
    // The scenario as a save names it, so F5 can write one.
    // M7: `--oob file` fights the order of battle in it; `--replay file`
    // watches a save.
    let oob_arg = launch.oob.as_ref().map(|path| {
        let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
        rl_sim::oob::Oob::parse(&text).unwrap_or_else(|e| panic!("{path}: {e}")).to_arg()
    });
    let (name, args) = scenario_of(&launch, oob_arg.as_ref());
    commands.insert_resource(ScenarioId { name: name.clone(), args: args.clone() });
    let task = AsyncComputeTaskPool::get().spawn(async move {
        if let Some(path) = &launch.replay {
            let save = rl_sim::save::Save::from_text(&std::fs::read_to_string(path).expect("save")).expect("save");
            if let Some(why) = save.refusal() {
                panic!("{path}: {why}");
            }
            let world = std::sync::Arc::new(save.world());
            let replay = rl_sim::replay::Replay::new(world, &save, 5 * 60).expect("the save's scenario");
            return (replay.sim.clone(), Some(replay));
        }
        (build(&launch, &name, &args), None)
    });
    commands.insert_resource(Loading(task));
}

/// The scenario a launch names, as a save names it (name and arguments).
fn scenario_of(launch: &Launch, oob_arg: Option<&String>) -> (String, Vec<String>) {
    let (name, args) = if let Some(path) = launch.load.as_ref().or(launch.replay.as_ref()) {
        let save = std::fs::read_to_string(path).ok().and_then(|t| rl_sim::save::Save::from_text(&t).ok()).expect("a readable save");
        (save.scenario.clone(), save.args.clone())
    } else if let Some(a) = oob_arg {
        ("oob".to_string(), vec![a.clone()])
    } else if launch.scenario == "campaign" {
        let mut a = vec![launch.paths[0].clone(), launch.paths[1].clone(), launch.divisions.to_string()];
        if launch.corps > 1 {
            a.push(format!("corps={}", launch.corps));
        }
        if launch.play {
            a.push("play".into());
        }
        ("campaign".to_string(), a)
    } else if launch.scenario == "training" {
        ("training".to_string(), vec![launch.drill.clone()])
    } else if launch.scenario == "march" {
        // ui: saved under the name `scenario::by_name` loads it by.
        ("meeting".to_string(), vec!["2".into()])
    } else if launch.auto {
        // ui: the general's standing order is part of the scenario.
        (launch.scenario.clone(), vec!["auto".into()])
    } else {
        (launch.scenario.clone(), vec![])
    };
    // terrain: the sky is part of the scenario, so a save keeps it.
    let mut args = args;
    // history: and so are the island's generation settings.
    if launch.load.is_none() && launch.replay.is_none() && !launch.settings.to_text().is_empty() {
        args.push(format!("world={}", launch.settings.to_text()));
    }
    if let Some(w) = &launch.weather
        && launch.load.is_none()
    {
        args.push(format!("weather={w}"));
    }
    (name, args)
}

/// Build the sim a launch asks for (off the main thread).
fn build(launch: &Launch, name: &str, args: &[String]) -> Sim {
    {
        if let Some(path) = &launch.load {
            let save = rl_sim::save::Save::from_text(&std::fs::read_to_string(path).expect("save")).expect("save");
            if let Some(why) = save.refusal() {
                panic!("{path}: {why}");
            }
            let world = std::sync::Arc::new(save.world());
            let sim = scenario::load(world, &save).expect("the save's scenario");
            if sim.hash() != save.hash {
                warn!("loaded {path}: state hash differs from the saved one");
            }
            return sim;
        }
        // The training ground has its own small map, laid by hand.
        let world = if name == "training" {
            std::sync::Arc::new(rl_world::World::training_ground())
        } else {
            std::sync::Arc::new(rl_world::World::generate_with(launch.world, launch.settings))
        };
        let mut sim = if name == "training" {
            let drill = rl_sim::training::Drill::parse(&launch.drill)
                .expect("--drill: parade, formations, range, pond, river, passing or volley");
            rl_sim::training::drill(world.clone(), drill).unwrap_or_else(|| {
                warn!("this island has no ground for the {} drill; the firing range instead", drill.name());
                rl_sim::training::drill(world, rl_sim::training::Drill::Range).expect("open ground")
            })
        } else if name == "campaign" || name == "oob" {
            scenario::by_name(world, name, args).expect("campaign paths: fire, shock or guns; or a valid order of battle")
        } else if launch.scenario == "march" {
            scenario::meeting(world, 2)
        } else if launch.men > 0 {
            scenario::grand_battle(world, launch.auto, launch.men)
        } else {
            scenario::battle(world, launch.auto)
        };
        if let Some(h) = launch.start_hour {
            sim.clock.start_s = (h * 3600.0) as i64;
        }
        // terrain: the sky asked for on the command line.
        match launch.weather.as_deref() {
            Some("changing") => sim.enable_weather(None),
            Some(k) => sim.enable_weather(Some(rl_sim::weather::Sky::parse(k).expect("weather: clear, cloudy, overcast, rain, storm, snow, fog or changing"))),
            None => {}
        }
        for _ in 0..launch.advance_s * TICKS_PER_SEC as u64 {
            sim.step();
        }
        sim
    }
}

fn finish_loading(mut commands: Commands, mut loading: ResMut<Loading>, mut next: ResMut<NextState<AppState>>, launch: Res<Launch>) {
    let Some((sim, replay)) = check_ready(&mut loading.0) else { return };
    if let Some(r) = replay {
        commands.insert_resource(crate::replay::ReplayRes::new(r));
    }
    // Centre render space on the armies, where precision matters.
    let n = sim.bns.len().max(1) as f32;
    let (x, y) = sim.bns.iter().fold((0.0, 0.0), |a, b| {
        let (x, y) = b.pos.to_f32();
        (a.0 + x / n, a.1 + y / n)
    });
    // terrain: or on the point asked for with `--look`.
    let (x, y) = launch.look.map_or((x, y), |l| (l.x, l.y));
    commands.insert_resource(Origin { x, y });
    commands.insert_resource(SimRes::new(sim));
    commands.remove_resource::<Loading>();
    next.set(AppState::Battle);
}

fn apply_commands(mut orders: MessageReader<Order>, mut s: ResMut<SimRes>) {
    for order in orders.read() {
        let result = match *order {
            Order::Sim(cmd) => s.sim.apply_as(crate::input::PLAYER, cmd),
            Order::BuildAndDig { side, kind, pos, facing, bn } => s
                .sim
                .apply_as(side, Command::PlaceWork { side, kind, pos, facing })
                .and_then(|()| {
                    let work = s.sim.works.len() as u32 - 1;
                    s.sim.apply_as(side, Command::Dig { bn, work })
                }),
        };
        s.last_rejection = result.err().map(|r| crate::command_ui::rejection_text(r).to_string());
    }
}

fn step_sim(time: Res<Time>, mut s: ResMut<SimRes>, mut cost: ResMut<crate::capture::Costs>) {
    if s.paused {
        return;
    }
    let t0 = std::time::Instant::now();
    let tick = 1.0 / TICKS_PER_SEC as f32;
    s.accum += time.delta_secs().min(0.1) * s.speed;
    let mut budget = 400; // never stall the frame
    let t_start = s.sim.tick;
    while s.accum >= tick && budget > 0 {
        let SimRes { sim, prev, .. } = &mut *s;
        // Regiments raised in a campaign add men: keep `prev` the same length.
        prev.clear();
        prev.extend_from_slice(&sim.soldiers.pos);
        let before = sim.tick;
        sim.step();
        // M9: a quiet campaign step covers a whole minute of the clock.
        let advanced = (sim.tick - before) as f32;
        s.accum -= tick * advanced;
        budget -= 1;
    }
    if budget == 0 {
        s.accum = 0.0;
    }
    let ran = (s.sim.tick - t_start) as f32 * tick;
    let dt = time.delta_secs().max(1e-3);
    s.effective = s.effective * 0.9 + 0.1 * (ran / dt);
    cost.sim += t0.elapsed().as_secs_f64();
}

#[cfg(test)]
mod tests {
    use super::*;
    use rl_world::WorldParams;

    fn app() -> App {
        let sim = scenario::skeleton_world(WorldParams { seed: 1809, size_m: 6_144, spacing_m: 16 });
        let mut app = App::new();
        app.add_message::<Order>().insert_resource(SimRes::new(sim)).add_systems(Update, apply_commands);
        app
    }

    fn near_bn(app: &App, bn: usize) -> (V2, V2) {
        let b = &app.world().resource::<SimRes>().sim.bns[bn];
        (b.pos + b.facing.scale(rl_core::fxi(30)), b.facing)
    }

    #[test]
    fn build_and_dig_places_then_tasks() {
        let mut app = app();
        let before = app.world().resource::<SimRes>().sim.works.len();
        let (pos, facing) = near_bn(&app, 0);
        app.world_mut().write_message(Order::BuildAndDig { side: Side::French, kind: WorkKind::Redoubt, pos, facing, bn: 0 });
        app.update();
        let s = app.world().resource::<SimRes>();
        assert_eq!(s.sim.works.len(), before + 1, "{:?} at {:?} on {}", s.last_rejection, pos.to_f32(), s.sim.world.ground_at(pos).name());
        assert_eq!(s.sim.bns[0].task, Some(before as u32));
        assert!(s.last_rejection.is_none());
    }

    #[test]
    fn locked_build_is_refused_and_nothing_is_dug() {
        let mut app = app();
        let before = app.world().resource::<SimRes>().sim.works.len();
        // The Allied loadout has no redoubt doctrine.
        let (pos, facing) = near_bn(&app, 3);
        app.world_mut().write_message(Order::BuildAndDig { side: Side::Allied, kind: WorkKind::Redoubt, pos, facing, bn: 3 });
        app.update();
        let s = app.world().resource::<SimRes>();
        assert_eq!(s.sim.works.len(), before);
        assert_eq!(s.last_rejection.as_deref(), Some(crate::command_ui::rejection_text(rl_sim::Rejection::Locked)));
    }

    /// M10 exit, through the game's own code paths: the campaign page's
    /// launch builds a campaign; the player's orders go in; the game saves;
    /// loading the save (as the menu's Load does) resumes it exactly.
    #[test]
    #[cfg_attr(not(feature = "slow-tests"), ignore = "slow tier, about a minute: run with cargo test-slow")]
    fn a_campaign_from_the_menu_saves_and_resumes_exactly() {
        let mut launch = crate::Launch::from_args();
        launch.world = WorldParams { seed: 7, size_m: 8_192, spacing_m: 16 };
        launch.scenario = "campaign".into();
        launch.paths = ["fire".into(), "guns".into()];
        launch.play = true;
        launch.divisions = 1;
        launch.corps = 2;
        launch.weather = None;
        launch.load = None;
        launch.replay = None;
        launch.oob = None;
        let (name, args) = scenario_of(&launch, None);
        assert!(args.contains(&"corps=2".to_string()) && args.contains(&"play".to_string()));
        let sim = build(&launch, &name, &args);
        let mut app = App::new();
        app.add_message::<Order>().insert_resource(SimRes::new(sim)).add_systems(Update, apply_commands);
        // Play: the army sheet's orders (bread, forced march, a coat) and a march.
        let (a, coat) = {
            let s = &app.world().resource::<SimRes>().sim;
            let a = s.bns.iter().find(|b| b.side == Side::French && b.kind == rl_sim::Arm::Infantry).unwrap();
            (a.id, s.custom.uniform(a.id).unwrap())
        };
        for cmd in [
            Command::IssueBread { bn: a },
            Command::ForcedMarch { bn: a, on: true },
            Command::Dress { bn: a, coat: rl_sim::custom::PALETTE[2].1, facings: coat.facings, headgear: coat.headgear },
            Command::CutFollowers { side: Side::French, train: 0 },
        ] {
            app.world_mut().write_message(Order::Sim(cmd));
            app.update();
            assert!(app.world().resource::<SimRes>().last_rejection.is_none(), "{cmd:?} refused");
        }
        let run = |s: &mut Sim, h: u64| {
            let end = s.tick + h * rl_sim::campaign::HOUR;
            while s.tick < end {
                s.step();
            }
        };
        run(&mut app.world_mut().resource_mut::<SimRes>().sim, 3);
        let path = std::env::temp_dir().join(format!("ridgeline_m10_{}.save", std::process::id()));
        let path = path.to_str().unwrap().to_string();
        let id = ScenarioId { name: name.clone(), args: args.clone() };
        save_game(app.world().resource::<SimRes>(), &id, &path).unwrap();
        // Resume, as the menu's Load does.
        let mut again = launch.clone();
        again.load = Some(path.clone());
        let (n2, a2) = scenario_of(&again, None);
        let mut resumed = build(&again, &n2, &a2);
        let live = &mut app.world_mut().resource_mut::<SimRes>().sim;
        assert_eq!(resumed.hash(), live.hash(), "the resumed game is the saved one");
        run(live, 2);
        run(&mut resumed, 2);
        assert_eq!(resumed.hash(), live.hash(), "and it goes on the same");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn orders_reach_the_command_log() {
        let mut app = app();
        let n = app.world().resource::<SimRes>().sim.log.len();
        app.world_mut().write_message(Order::Sim(Command::Halt { bn: 0 }));
        app.update();
        assert_eq!(app.world().resource::<SimRes>().sim.log.len(), n + 1);
    }
}
