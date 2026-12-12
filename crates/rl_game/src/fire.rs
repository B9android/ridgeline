//! Fire: what a shot looks like. Every musket and gun that fired since the
//! last frame throws a flash and a jet of powder smoke out of its muzzle,
//! along the line it fired; the pan flashes at the lock. Shot strikes where
//! the sim says it struck ([`rl_sim::Sim::impacts`]), late by its flight: a
//! round shot's first graze throws up a fountain of earth with a flash and a
//! cloud of dust, each ricochet a smaller one; canister rakes the ground in
//! front of its target; musket balls kick up spurts round the men they miss.
//!
//! [`Salvoes`] is this frame's list of who fired and what struck, read by the
//! sound (`sound.rs`) as well, so what you hear is what you see.
//!
//! The lingering smoke bank is `effects.rs`'s, drawn from the sim's smoke
//! field. Nothing here touches the sim.

use crate::{AppState, GameSet, Origin, meshes, sim_bridge::SimRes, to3};
use bevy::{light::NotShadowCaster, prelude::*};
use rl_sim::{Arm, FireMode, ImpactKind, TICKS_PER_SEC};

pub struct FirePlugin;

impl Plugin for FirePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Salvoes>()
            .add_systems(OnEnter(AppState::Battle), setup)
            .add_systems(Update, (collect, spawn_shots, spawn_due, animate).chain().in_set(GameSet::Sync));
    }
}

/// One battalion's fire this frame.
#[derive(Clone, Copy, Debug)]
pub struct Salvo {
    /// World metres, where the battalion stands.
    pub at: Vec2,
    /// Muskets (or guns) that went off.
    pub n: u32,
    pub guns: bool,
    pub mode: FireMode,
}

/// What struck, with when it lands (sim seconds) and where.
#[derive(Clone, Copy, Debug)]
pub struct Strike {
    pub kind: ImpactKind,
    pub at: Vec2,
    pub from: Vec2,
    pub lands: f32,
}

/// This frame's fire, for the effects and the sound.
#[derive(Resource, Default)]
pub struct Salvoes {
    pub salvoes: Vec<Salvo>,
    pub strikes: Vec<Strike>,
    /// Shots: muzzle point (world x, y, height), direction, gun or musket.
    shots: Vec<(Vec3, Vec2, bool)>,
    /// The tick up to which fire has been collected.
    seen: u64,
    started: bool,
}

const MAX_PUFFS: usize = 7000;
const MAX_BITS: usize = 3000;
const MAX_LIGHTS: usize = 10;
const SMOKE_LEVELS: usize = 8;
/// Round shot flies at about this, m/s, slowing on each ricochet.
const BALL_MPS: f32 = 420.0;
const MUSKET_MPS: f32 = 380.0;

#[derive(Resource)]
struct FireAssets {
    puff: Handle<Mesh>,
    chunk: Handle<Mesh>,
    ball: Handle<Mesh>,
    smoke: Vec<Handle<StandardMaterial>>,
    dust: Vec<Handle<StandardMaterial>>,
    flash: Handle<StandardMaterial>,
    flash_hot: Handle<StandardMaterial>,
    earth: Handle<StandardMaterial>,
    iron: Handle<StandardMaterial>,
}

/// A cloud of smoke or dust: blown out at `v` (m/s), slowed by the air
/// (`tau` s), carried by the wind, growing and thinning.
#[derive(Component)]
struct Puff {
    p: Vec3,
    v: Vec3,
    tau: f32,
    born: f32,
    life: f32,
    size: f32,
    grow: f32,
    lift: f32,
    dust: bool,
}

/// A flash: a muzzle, a pan, a ball striking. Brief and bright.
#[derive(Component)]
struct Flash {
    p: Vec3,
    born: f32,
    life: f32,
    size: f32,
}

/// Earth thrown up by a ball: falls back under gravity.
#[derive(Component)]
struct Clod {
    p: Vec3,
    v: Vec3,
    born: f32,
    life: f32,
    spin: Vec3,
}

/// A round shot in flight, along its grazes.
#[derive(Component)]
struct Ball {
    /// Waypoints (world x, y, height) and the sim second it reaches each.
    path: Vec<(Vec3, f32)>,
}

/// A muzzle or impact light, for a moment.
#[derive(Component)]
struct Glow {
    born: f32,
    life: f32,
    lumens: f32,
}

/// An effect waiting for its shot to arrive.
struct Due {
    at: f32,
    kind: ImpactKind,
    p: Vec2,
    from: Vec2,
}

#[derive(Resource, Default)]
struct Pending(Vec<Due>);

fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    let levels = |materials: &mut Assets<StandardMaterial>, rgb: [f32; 3], a0: f32| -> Vec<Handle<StandardMaterial>> {
        (0..SMOKE_LEVELS)
            .map(|i| {
                let a = a0 * (1.0 - i as f32 / SMOKE_LEVELS as f32);
                materials.add(StandardMaterial {
                    base_color: Color::srgba(rgb[0], rgb[1], rgb[2], a),
                    alpha_mode: AlphaMode::Blend,
                    perceptual_roughness: 1.0,
                    reflectance: 0.0,
                    ..default()
                })
            })
            .collect()
    };
    let smoke = levels(&mut materials, [0.94, 0.93, 0.91], 0.78);
    let dust = levels(&mut materials, [0.46, 0.38, 0.28], 0.8);
    let glow = |materials: &mut Assets<StandardMaterial>, c: LinearRgba| {
        materials.add(StandardMaterial {
            base_color: Color::srgba(1.0, 0.8, 0.45, 0.9),
            emissive: c,
            unlit: true,
            alpha_mode: AlphaMode::Add,
            ..default()
        })
    };
    let flash = glow(&mut materials, LinearRgba::rgb(14.0, 7.5, 2.2));
    let flash_hot = glow(&mut materials, LinearRgba::rgb(40.0, 24.0, 9.0));
    let earth = materials.add(StandardMaterial { base_color: Color::srgb(0.3, 0.23, 0.16), perceptual_roughness: 1.0, ..default() });
    let iron = materials.add(StandardMaterial { base_color: Color::srgb(0.08, 0.08, 0.09), perceptual_roughness: 0.5, metallic: 0.6, ..default() });
    commands.insert_resource(FireAssets {
        puff: meshes.add(meshes::smoke_puff()),
        chunk: meshes.add(Cuboid::new(0.22, 0.16, 0.2)),
        ball: meshes.add(Sphere::new(0.12).mesh().ico(1).expect("ball mesh")),
        smoke,
        dust,
        flash,
        flash_hot,
        earth,
        iron,
    });
    commands.insert_resource(Pending::default());
}

/// Sim seconds now, with the part-tick being blended.
fn sim_secs(s: &SimRes) -> f32 {
    s.sim.tick as f32 / TICKS_PER_SEC as f32 + s.sub_tick_s()
}

fn wind(s: &SimRes) -> Vec2 {
    let (x, y) = s.sim.smoke.wind.to_f32();
    Vec2::new(x, y)
}

/// Gather who fired and what struck since the last frame.
fn collect(s: Res<SimRes>, mut out: ResMut<Salvoes>) {
    let sim = &s.sim;
    out.salvoes.clear();
    out.strikes.clear();
    out.shots.clear();
    // The first frame, or a jump (a load, a replay scrubbed): start from now.
    if !out.started || sim.tick < out.seen || sim.tick > out.seen + 8 * TICKS_PER_SEC as u64 {
        out.started = true;
        out.seen = sim.tick;
        return;
    }
    if sim.tick == out.seen {
        return;
    }
    let from = out.seen;
    out.seen = sim.tick;
    let tick_s = 1.0 / TICKS_PER_SEC as f32;
    for b in &sim.bns {
        if b.aggregated || b.alive == 0 || b.kind == Arm::Cavalry || b.volley_tick == u64::MAX || b.volley_tick < from {
            continue;
        }
        let guns = b.kind == Arm::Artillery;
        let (first, men) = (b.first as usize, b.men as usize);
        let (bfx, bfy) = b.facing.to_f32();
        let mut n = 0;
        for k in first..first + men {
            let f = sim.soldiers.fired[k];
            if f == u64::MAX || f < from {
                continue;
            }
            n += 1;
            let (x, y) = sim.soldiers.pos[k].to_f32();
            let p = if guns {
                // The gun stands two metres ahead of its captain; its muzzle
                // a little more than a metre beyond.
                Vec3::new(x + bfx * 3.4, y + bfy * 3.4, 1.05)
            } else {
                let (fx, fy) = sim.soldiers.facing[k].to_f32();
                // The muzzle of a levelled musket (see PRESENT in figure.wesl).
                Vec3::new(x + fx * 1.5 - fy * 0.1, y + fy * 1.5 + fx * 0.1, 1.38)
            };
            let d = if guns { Vec2::new(bfx, bfy) } else { Vec2::from(sim.soldiers.facing[k].to_f32()) };
            out.shots.push((p, d.normalize_or(Vec2::Y), guns));
        }
        if n > 0 {
            let (x, y) = b.pos.to_f32();
            out.salvoes.push(Salvo { at: Vec2::new(x, y), n, guns, mode: b.fire.mode });
        }
    }
    for m in sim.impacts.iter().filter(|m| m.tick >= from && m.tick < sim.tick) {
        let (ax, ay) = m.at.to_f32();
        let (fx, fy) = m.from.to_f32();
        let (at, fr) = (Vec2::new(ax, ay), Vec2::new(fx, fy));
        let fired = m.tick as f32 * tick_s;
        let d = at.distance(fr);
        let lands = fired
            + match m.kind {
                // Ricochets slow: each hop at about two thirds of the speed.
                ImpactKind::Graze | ImpactKind::Bounce => d / (BALL_MPS * if m.kind == ImpactKind::Bounce { 0.65 } else { 1.0 }),
                ImpactKind::Canister => d / BALL_MPS,
                ImpactKind::Ball | ImpactKind::Hit => d / MUSKET_MPS,
            };
        out.strikes.push(Strike { kind: m.kind, at, from: fr, lands });
    }
}

/// Muzzle flashes, pan flashes and the jets of smoke; strikes queued for
/// when their shot arrives; round shot set flying.
fn spawn_shots(
    mut commands: Commands,
    s: Res<SimRes>,
    fx: Res<FireAssets>,
    fire: Res<Salvoes>,
    mut pending: ResMut<Pending>,
    puffs: Query<(), With<Puff>>,
    bits: Query<(), Or<(With<Flash>, With<Clod>)>>,
    lights: Query<(), With<Glow>>,
    origin: Res<Origin>,
) {
    if fire.shots.is_empty() && fire.strikes.is_empty() {
        return;
    }
    let now = sim_secs(&s);
    let w = &s.sim.world;
    let mut room = MAX_PUFFS.saturating_sub(puffs.iter().count());
    let mut bits_room = MAX_BITS.saturating_sub(bits.iter().count());
    let mut lights_room = MAX_LIGHTS.saturating_sub(lights.iter().count());
    // In a big volley not every musket needs its own cloud: the jets merge.
    let muskets = fire.shots.iter().filter(|s| !s.2).count();
    let every = (muskets / 900).max(1);
    for (i, &(p, d, gun)) in fire.shots.iter().enumerate() {
        let ground = w.height_f32(p.x, p.y).max(0.0);
        let at = Vec3::new(p.x, p.y, ground + p.z);
        let r = hash(i as u32 ^ s.sim.tick as u32);
        if gun {
            // A gun: a great flash, a long jet of smoke, the ground round the
            // muzzle blasted into a ring of dust.
            if bits_room > 0 {
                commands.spawn(flash_bundle(&fx, Flash { p: at + d.extend(0.0) * 1.5, born: now, life: 0.16, size: 3.6 }, true));
                bits_room -= 1;
            }
            if lights_room > 0 {
                commands.spawn((
                    Glow { born: now, life: 0.22, lumens: 9.0e6 },
                    PointLight { color: Color::srgb(1.0, 0.72, 0.4), intensity: 0.0, range: 90.0, ..default() },
                    Transform::from_translation(to3(&origin, at.x, at.y, at.z + 1.0)),
                ));
                lights_room -= 1;
            }
            for j in 0..8 {
                if room == 0 {
                    break;
                }
                let k = j as f32 / 7.0;
                let spread = Vec2::new(-d.y, d.x) * (rand(r, j) - 0.5) * 6.0;
                let v = (d * (34.0 - 22.0 * k) + spread).extend(1.5 + 2.0 * rand(r, j + 9));
                commands.spawn(puff_bundle(&fx, Puff { p: at, v, tau: 0.45 + 0.4 * k, born: now, life: 16.0 + 6.0 * k, size: 2.2 + 1.6 * k, grow: 2.8, lift: 0.25, dust: false }));
                room -= 1;
            }
            for j in 0..6 {
                if room == 0 {
                    break;
                }
                let a = std::f32::consts::TAU * (j as f32 / 6.0 + rand(r, j + 20) * 0.1);
                let out = Vec2::new(a.cos(), a.sin()) * 9.0 + d * 6.0;
                let p0 = Vec3::new(at.x, at.y, ground + 0.3);
                commands.spawn(puff_bundle(&fx, Puff { p: p0, v: out.extend(0.6), tau: 0.4, born: now, life: 6.0, size: 1.4, grow: 2.2, lift: 0.15, dust: true }));
                room -= 1;
            }
        } else {
            // A musket: flash at the muzzle and the pan; a jet of smoke
            // a few metres out along the line of fire.
            if bits_room > 1 {
                commands.spawn(flash_bundle(&fx, Flash { p: at + d.extend(0.0) * 0.25, born: now, life: 0.09, size: 0.75 }, false));
                let pan = Vec3::new(at.x - d.x * 1.15, at.y - d.y * 1.15, at.z + 0.04);
                commands.spawn(flash_bundle(&fx, Flash { p: pan, born: now, life: 0.05, size: 0.3 }, false));
                bits_room -= 2;
            }
            if !i.is_multiple_of(every) || room < 3 {
                continue;
            }
            let side = Vec2::new(-d.y, d.x) * (rand(r, 1) - 0.5) * 1.6;
            // The jet: fast, short, blooming; a slower cloud at the muzzle.
            commands.spawn(puff_bundle(&fx, Puff { p: at, v: (d * (17.0 + 5.0 * rand(r, 2)) + side).extend(0.6), tau: 0.3, born: now, life: 9.0, size: 0.75, grow: 3.2, lift: 0.22, dust: false }));
            commands.spawn(puff_bundle(&fx, Puff { p: at, v: (d * 6.0 + side * 0.5).extend(0.3), tau: 0.35, born: now, life: 10.0, size: 0.95, grow: 2.8, lift: 0.18, dust: false }));
            // The pan's own little cloud, at the lock.
            let pan = Vec3::new(at.x - d.x * 1.15, at.y - d.y * 1.15, at.z + 0.1);
            commands.spawn(puff_bundle(&fx, Puff { p: pan, v: Vec3::new(0.0, 0.0, 1.2), tau: 0.4, born: now, life: 5.0, size: 0.35, grow: 2.0, lift: 0.3, dust: false }));
            room -= 3;
        }
    }
    // Round shot: the ball itself, skipping from graze to graze.
    let mut shots: Vec<&Strike> = fire.strikes.iter().filter(|m| matches!(m.kind, ImpactKind::Graze | ImpactKind::Bounce)).collect();
    shots.sort_by(|a, b| (a.from.x, a.from.y, a.lands).partial_cmp(&(b.from.x, b.from.y, b.lands)).unwrap_or(std::cmp::Ordering::Equal));
    let mut i = 0;
    while i < shots.len() {
        let from = shots[i].from;
        let mut j = i;
        let fired = shots[i].lands - shots[i].at.distance(from) / BALL_MPS;
        let h0 = w.height_f32(from.x, from.y).max(0.0) + 1.05;
        let mut path = vec![(Vec3::new(from.x, from.y, h0), fired)];
        while j < shots.len() && shots[j].from == from {
            let m = shots[j];
            path.push((Vec3::new(m.at.x, m.at.y, w.height_f32(m.at.x, m.at.y).max(0.0) + 0.1), m.lands));
            j += 1;
        }
        // Times along the hops, in order of distance.
        path.sort_by(|a, b| a.1.total_cmp(&b.1));
        commands.spawn((
            Ball { path },
            Mesh3d(fx.ball.clone()),
            MeshMaterial3d(fx.iron.clone()),
            Transform::from_translation(to3(&origin, from.x, from.y, h0)).with_scale(Vec3::ZERO),
        ));
        i = j;
    }
    for m in &fire.strikes {
        // Most musket hits are seen as the man falling; a few kick up dust.
        pending.0.push(Due { at: m.lands, kind: m.kind, p: m.at, from: m.from });
    }
}

/// Strikes whose shot has arrived.
fn spawn_due(
    mut commands: Commands,
    s: Res<SimRes>,
    fx: Res<FireAssets>,
    mut pending: ResMut<Pending>,
    puffs: Query<(), With<Puff>>,
    bits: Query<(), Or<(With<Flash>, With<Clod>)>>,
    lights: Query<(), With<Glow>>,
    origin: Res<Origin>,
) {
    let now = sim_secs(&s);
    if pending.0.is_empty() {
        return;
    }
    // A replay scrubbed back: forget what was waiting.
    pending.0.retain(|d| d.at < now + 30.0);
    let mut due = Vec::new();
    pending.0.retain(|d| {
        if d.at <= now {
            due.push((d.at, d.kind, d.p, d.from));
            false
        } else {
            true
        }
    });
    let w = &s.sim.world;
    let mut room = MAX_PUFFS.saturating_sub(puffs.iter().count());
    let mut bits_room = MAX_BITS.saturating_sub(bits.iter().count());
    let mut lights_room = MAX_LIGHTS.saturating_sub(lights.iter().count());
    for (n, (_, kind, p, from)) in due.into_iter().enumerate() {
        let g = w.height_f32(p.x, p.y).max(0.0);
        let at = Vec3::new(p.x, p.y, g);
        let d = (p - from).normalize_or(Vec2::Y);
        let r = hash((p.x * 13.0) as u32 ^ (p.y * 7.0) as u32 ^ n as u32);
        let (clods, clouds, size, flash) = match kind {
            ImpactKind::Graze => (26, 7, 2.6, 3.2),
            ImpactKind::Bounce => (12, 3, 1.6, 0.0),
            ImpactKind::Canister => (0, 0, 0.0, 0.0),
            ImpactKind::Ball => (0, 1, 0.3, 0.0),
            ImpactKind::Hit => (0, 1, 0.25, 0.0),
        };
        if kind == ImpactKind::Canister {
            // A cone of balls ploughing the ground round the target.
            for j in 0..14 {
                if room == 0 {
                    break;
                }
                let along = (rand(r, j) - 0.3) * 30.0;
                let across = (rand(r, j + 40) - 0.5) * (10.0 + along.abs() * 0.5);
                let q = p + d * along + Vec2::new(-d.y, d.x) * across;
                let gq = w.height_f32(q.x, q.y).max(0.0);
                commands.spawn(puff_bundle(&fx, Puff { p: Vec3::new(q.x, q.y, gq + 0.1), v: (d * 3.0).extend(3.0), tau: 0.25, born: now, life: 3.5, size: 0.45, grow: 2.4, lift: 0.2, dust: true }));
                room -= 1;
            }
            continue;
        }
        if flash > 0.0 && bits_room > 0 {
            commands.spawn(flash_bundle(&fx, Flash { p: at + Vec3::Z * 0.8, born: now, life: 0.2, size: flash }, true));
            bits_room -= 1;
            if lights_room > 0 {
                commands.spawn((
                    Glow { born: now, life: 0.25, lumens: 5.0e6 },
                    PointLight { color: Color::srgb(1.0, 0.7, 0.4), intensity: 0.0, range: 60.0, ..default() },
                    Transform::from_translation(to3(&origin, at.x, at.y, at.z + 1.5)),
                ));
                lights_room -= 1;
            }
        }
        // The fountain: clods thrown up and forward, along the ball's way.
        for j in 0..clods {
            if bits_room == 0 {
                break;
            }
            let a = std::f32::consts::TAU * rand(r, j);
            let out = Vec2::new(a.cos(), a.sin()) * (1.5 + 3.5 * rand(r, j + 50)) + d * (2.0 + 4.0 * rand(r, j + 70));
            let up = 6.0 + 9.0 * rand(r, j + 90) * if kind == ImpactKind::Graze { 1.0 } else { 0.6 };
            commands.spawn((
                Clod { p: at + Vec3::Z * 0.2, v: out.extend(up), born: now, life: 3.0, spin: Vec3::new(rand(r, j + 3), rand(r, j + 5), rand(r, j + 7)) * 12.0 },
                Mesh3d(fx.chunk.clone()),
                MeshMaterial3d(fx.earth.clone()),
                NotShadowCaster,
                Transform::from_translation(to3(&origin, at.x, at.y, at.z)).with_scale(Vec3::splat(0.6 + rand(r, j + 11))),
            ));
            bits_room -= 1;
        }
        // The cloud: a column of earth and dust, then a spreading pall.
        for j in 0..clouds {
            if room == 0 {
                break;
            }
            let k = j as f32 / clouds.max(1) as f32;
            let up = if clouds > 1 { 3.0 + 9.0 * (1.0 - k) } else { 1.5 };
            let v = (d * 2.0 + Vec2::new(rand(r, j + 30) - 0.5, rand(r, j + 31) - 0.5) * 4.0).extend(up);
            let life = if clouds > 1 { 7.0 + 5.0 * k } else { 2.2 };
            commands.spawn(puff_bundle(&fx, Puff { p: at + Vec3::Z * 0.2, v, tau: 0.5, born: now, life, size: size * (0.7 + 0.6 * k), grow: 2.6, lift: 0.2, dust: true }));
            room -= 1;
        }
    }
}

fn puff_bundle(fx: &FireAssets, p: Puff) -> impl Bundle {
    let mat = if p.dust { fx.dust[0].clone() } else { fx.smoke[0].clone() };
    (p, Mesh3d(fx.puff.clone()), MeshMaterial3d(mat), NotShadowCaster, Transform::from_scale(Vec3::ZERO))
}

fn flash_bundle(fx: &FireAssets, f: Flash, hot: bool) -> impl Bundle {
    let mat = if hot { fx.flash_hot.clone() } else { fx.flash.clone() };
    (f, Mesh3d(fx.puff.clone()), MeshMaterial3d(mat), NotShadowCaster, Transform::from_scale(Vec3::ZERO))
}

/// Move, grow, fade and retire every effect.
fn animate(
    mut commands: Commands,
    s: Res<SimRes>,
    origin: Res<Origin>,
    fx: Res<FireAssets>,
    mut puffs: Query<(Entity, &Puff, &mut Transform, &mut MeshMaterial3d<StandardMaterial>), (Without<Flash>, Without<Clod>, Without<Ball>)>,
    mut flashes: Query<(Entity, &Flash, &mut Transform), (Without<Puff>, Without<Clod>, Without<Ball>)>,
    mut clods: Query<(Entity, &Clod, &mut Transform), (Without<Puff>, Without<Flash>, Without<Ball>)>,
    mut balls: Query<(Entity, &Ball, &mut Transform), (Without<Puff>, Without<Flash>, Without<Clod>)>,
    mut glows: Query<(Entity, &Glow, &mut PointLight)>,
) {
    let now = sim_secs(&s);
    let w = &s.sim.world;
    let wind = wind(&s);
    for (e, p, mut tr, mut mat) in &mut puffs {
        let age = now - p.born;
        let t = age / p.life;
        if !(0.0..1.0).contains(&t) {
            if t >= 1.0 || age < -30.0 {
                commands.entity(e).despawn();
            }
            continue;
        }
        // Thrown out, slowed by the air; the wind takes it as it slows.
        let thrown = p.v * p.tau * (1.0 - (-age / p.tau).exp());
        let calm = 1.0 - (-age / (p.tau * 3.0)).exp();
        let x = p.p.x + thrown.x + wind.x * age * calm;
        let y = p.p.y + thrown.y + wind.y * age * calm;
        let h = (p.p.z + thrown.z + p.lift * age).max(w.height_f32(x, y).max(0.0) + 0.2);
        // Blooms fast as it leaves the muzzle, then spreads slowly.
        let grow = p.size * (1.0 + p.grow * (1.0 - (-age * 2.2).exp()) + 0.8 * t);
        tr.translation = to3(&origin, x, y, h);
        tr.scale = Vec3::new(grow, grow * 0.8, grow);
        let level = ((t.sqrt() * SMOKE_LEVELS as f32) as usize).min(SMOKE_LEVELS - 1);
        let want = if p.dust { &fx.dust[level] } else { &fx.smoke[level] };
        if &mat.0 != want {
            mat.0 = want.clone();
        }
    }
    for (e, f, mut tr) in &mut flashes {
        let t = (now - f.born) / f.life;
        if !(0.0..1.0).contains(&t) {
            if t >= 1.0 || t < -30.0 {
                commands.entity(e).despawn();
            }
            continue;
        }
        // Full at once, then gone.
        let k = f.size * (0.6 + 0.4 * t) * (1.0 - t * t);
        tr.translation = to3(&origin, f.p.x, f.p.y, f.p.z - 0.4 * k);
        tr.scale = Vec3::splat(k);
    }
    for (e, c, mut tr) in &mut clods {
        let age = now - c.born;
        let x = c.p.x + c.v.x * age;
        let y = c.p.y + c.v.y * age;
        let h = c.p.z + c.v.z * age - 4.9 * age * age;
        let g = w.height_f32(x, y).max(0.0);
        if age > c.life || age < 0.0 || (age > 0.2 && h < g) {
            commands.entity(e).despawn();
            continue;
        }
        tr.translation = to3(&origin, x, y, h);
        tr.rotation = Quat::from_euler(EulerRot::XYZ, c.spin.x * age, c.spin.y * age, c.spin.z * age);
    }
    for (e, b, mut tr) in &mut balls {
        let (end, last) = b.path[b.path.len() - 1];
        if now > last + 0.05 || now < b.path[0].1 - 1.0 {
            let _ = end;
            commands.entity(e).despawn();
            continue;
        }
        let Some(i) = b.path.windows(2).position(|w| now >= w[0].1 && now < w[1].1) else {
            tr.scale = Vec3::ZERO;
            continue;
        };
        let (a, ta) = b.path[i];
        let (c, tc) = b.path[i + 1];
        let u = ((now - ta) / (tc - ta).max(0.001)).clamp(0.0, 1.0);
        let q = a.lerp(c, u);
        // A flat arc to the first graze, then low hops.
        let hop = if i == 0 { 0.6 } else { (a.distance(c) / 60.0).min(2.5) };
        let h = q.z + hop * 4.0 * u * (1.0 - u);
        tr.translation = to3(&origin, q.x, q.y, h);
        tr.scale = Vec3::ONE;
    }
    for (e, g, mut light) in &mut glows {
        let t = (now - g.born) / g.life;
        if !(0.0..1.0).contains(&t) {
            if t >= 1.0 || t < -30.0 {
                commands.entity(e).despawn();
            }
            continue;
        }
        light.intensity = g.lumens * (1.0 - t) * (1.0 - t);
    }
}

fn hash(x: u32) -> u32 {
    let mut h = x.wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B;
    h ^= h >> 15;
    h = h.wrapping_mul(0xC2B2_AE35);
    h ^ (h >> 13)
}

/// A pseudo-random 0..1 from a seed and an index.
fn rand(seed: u32, i: u32) -> f32 {
    (hash(seed ^ i.wrapping_mul(0x27D4_EB2F)) >> 8) as f32 / (1u32 << 24) as f32
}
