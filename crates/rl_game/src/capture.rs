//! `--screenshot path [--frames N]`: render N battle frames, save, exit.
//! Used for visual regression shots and docs.
//!
//! `--bench N`: after a warm-up, time N frames and print where the time went
//! (whole frame, sim stepping, placing figures), then exit.

use crate::{GameSet, Launch};
use bevy::{
    prelude::*,
    render::view::screenshot::{Screenshot, save_to_disk},
};

pub struct CapturePlugin;

impl Plugin for CapturePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Frames>()
            .init_resource::<Costs>()
            .add_systems(Update, (capture, bench).in_set(GameSet::Present));
    }
}

#[derive(Resource, Default)]
struct Frames(u32);

fn capture(launch: Res<Launch>, mut n: ResMut<Frames>, mut commands: Commands, mut exit: MessageWriter<AppExit>) {
    let Some(path) = launch.screenshot.clone() else { return };
    n.0 += 1;
    if n.0 == launch.frames {
        commands.spawn(Screenshot::primary_window()).observe(save_to_disk(path));
    }
    if n.0 == launch.frames + 20 {
        exit.write(AppExit::Success);
    }
}

/// Seconds spent this run in the sim and in placing figures (accumulated).
#[derive(Resource, Default)]
pub struct Costs {
    pub sim: f64,
    pub figures: f64,
}

#[derive(Default)]
struct Bench {
    n: u32,
    frames: Vec<f64>,
    sim0: f64,
    fig0: f64,
}

const WARMUP: u32 = 60;

fn bench(
    launch: Res<Launch>,
    time: Res<Time<Real>>,
    costs: Res<Costs>,
    s: Res<crate::sim_bridge::SimRes>,
    mut b: Local<Bench>,
    mut exit: MessageWriter<AppExit>,
) {
    if launch.bench_frames == 0 {
        return;
    }
    b.n += 1;
    if b.n == WARMUP {
        b.sim0 = costs.sim;
        b.fig0 = costs.figures;
        return;
    }
    if b.n < WARMUP {
        return;
    }
    b.frames.push(time.delta_secs_f64());
    if b.frames.len() as u32 == launch.bench_frames {
        let n = b.frames.len() as f64;
        let mut v = b.frames.clone();
        v.sort_by(|a, b| a.total_cmp(b));
        let mean = v.iter().sum::<f64>() / n;
        let p95 = v[((n * 0.95) as usize).min(v.len() - 1)];
        let standing = s.sim.soldiers.state.iter().filter(|&&st| st != rl_sim::SoldierState::Down).count();
        println!(
            "bench: {} men ({} standing), {} frames: mean {:.1} ms ({:.1} fps), p95 {:.1} ms | per frame: sim {:.2} ms, figure sync {:.2} ms",
            s.sim.soldiers.len(),
            standing,
            v.len(),
            mean * 1e3,
            1.0 / mean,
            p95 * 1e3,
            (costs.sim - b.sim0) / n * 1e3,
            (costs.figures - b.fig0) / n * 1e3,
        );
        exit.write(AppExit::Success);
    }
}
