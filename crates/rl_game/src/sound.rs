//! M10: the sound of the field. Musketry, guns, drums and the field itself,
//! all synthesised at start-up (no sound files): a musket's crack and boom,
//! the crackle of fire at will, the ripple of a rank's volley and the great
//! tearing crash of a battalion's, the blast and rumble of a gun, the crump
//! of a round shot striking the ground, a drum beating the pas de charge,
//! and wind over the grass with birds by day.
//!
//! What is heard follows the sim (through `fire.rs`'s list of this frame's
//! fire): a battalion or battery that fired is heard from where the camera
//! is, quieter with distance and late by the speed of sound; how many
//! muskets went off picks the sound; shot is heard where it strikes, once it
//! has flown there; drums beat while our foot advance in column near
//! the camera; the field is always there, softer when the camera is high.
//! Sound never touches the sim, so it cannot change a replay.
//!
//! F9 mutes and unmutes. `RIDGELINE_MUTE=1` starts muted.

use crate::sim_bridge::SimRes;
use bevy::audio::{AddAudioSource, ChannelCount, Decodable, PlaybackMode, PlaybackSettings, SampleRate, Source, Volume};
use bevy::prelude::*;
use bevy::reflect::TypePath;
use core::time::Duration;
use rl_sim::{Arm, Formation, Morale, Side};
use std::sync::Arc;

/// Samples a second.
pub const RATE: u32 = 22_050;
/// At most this many one-shot sounds at once.
const MAX_VOICES: usize = 24;
/// Speed of sound, m/s.
const SOUND_MPS: f32 = 340.0;

/// A synthesised clip: mono samples.
#[derive(Asset, TypePath, Clone)]
pub struct Clip {
    pub samples: Arc<[f32]>,
}

pub struct ClipDecoder {
    samples: Arc<[f32]>,
    at: usize,
}

impl Iterator for ClipDecoder {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        let s = self.samples.get(self.at).copied();
        self.at += 1;
        s
    }
}

impl Source for ClipDecoder {
    fn current_span_len(&self) -> Option<usize> {
        Some(self.samples.len().saturating_sub(self.at))
    }
    fn channels(&self) -> ChannelCount {
        ChannelCount::new(1).expect("one channel")
    }
    fn sample_rate(&self) -> SampleRate {
        SampleRate::new(RATE).expect("a rate")
    }
    fn total_duration(&self) -> Option<Duration> {
        Some(Duration::from_secs_f32(self.samples.len() as f32 / RATE as f32))
    }
}

impl Decodable for Clip {
    type Decoder = ClipDecoder;
    fn decoder(&self) -> ClipDecoder {
        ClipDecoder { samples: self.samples.clone(), at: 0 }
    }
}

/// A small noise source for the synthesis (not the sim's RNG).
struct Noise(u64);
impl Noise {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 40) as f32 / (1u64 << 24) as f32) * 2.0 - 1.0
    }
}

fn secs(s: f32) -> usize {
    (s * RATE as f32) as usize
}

/// Scale a clip so its loudest sample is `peak`.
fn normalise(mut v: Vec<f32>, peak: f32) -> Vec<f32> {
    let m = v.iter().fold(0.0f32, |a, &x| a.max(x.abs())).max(1e-6);
    for x in &mut v {
        *x *= peak / m;
    }
    v
}

/// Soft-clip a clip: a musket shot is louder than a clean recording, so
/// squash the peaks and keep the body (more loudness for the same peak).
fn drive(mut v: Vec<f32>, k: f32) -> Vec<f32> {
    let n = k.tanh();
    for x in &mut v {
        *x = (*x * k).tanh() / n;
    }
    v
}

/// Mix `src` into `out` at sample `at`, scaled.
fn mix(out: &mut [f32], src: &[f32], at: usize, gain: f32) {
    for (j, s) in src.iter().enumerate() {
        if let Some(o) = out.get_mut(at + j) {
            *o += s * gain;
        }
    }
}

/// Echo off the hills: a few late, softer copies.
fn echo(out: &mut [f32], taps: &[(f32, f32)]) {
    for &(delay, gain) in taps {
        let d = secs(delay);
        for i in (d..out.len()).rev() {
            out[i] += out[i - d] * gain;
        }
    }
}

/// One musket: the crack of the charge, the boom of the barrel, a short
/// rough tail.
pub fn musket(seed: u64) -> Vec<f32> {
    let mut n = Noise(seed | 1);
    let len = secs(0.45);
    let (mut lp, mut out) = (0.0f32, Vec::with_capacity(len));
    let pitch = 85.0 + (seed % 23) as f32;
    for i in 0..len {
        let t = i as f32 / RATE as f32;
        let x = n.next();
        lp += (x - lp) * 0.22;
        let crack = x * (-t / 0.005).exp() * 1.3;
        let boom = (std::f32::consts::TAU * pitch * t).sin() * (-t / 0.05).exp() * 0.9;
        let tail = lp * 0.75 * (-t / 0.1).exp();
        out.push(crack + boom + tail);
    }
    normalise(drive(out, 2.2), 0.95)
}

/// Muskets going off: `count` of them within `spread` seconds, with an echo,
/// `len` seconds in all. `boom` adds the deep thud of many going together.
fn salvo(seed: u64, count: u64, spread: f32, len: f32, boom: f32) -> Vec<f32> {
    let mut out = vec![0.0f32; secs(len)];
    let mut n = Noise(seed.wrapping_mul(0x9E37_79B9) | 1);
    for k in 0..count {
        let u = (n.next() + 1.0) * 0.5;
        let start = secs(u.powf(1.6) * spread);
        let m = musket(seed.wrapping_add(k * 7919));
        let gain = 0.55 + 0.45 * (n.next() + 1.0) * 0.5;
        mix(&mut out, &m, start, gain);
    }
    if boom > 0.0 {
        let mut lp = 0.0f32;
        for i in 0..secs(1.2).min(out.len()) {
            let t = i as f32 / RATE as f32;
            lp += (n.next() - lp) * 0.04;
            let thud = (std::f32::consts::TAU * (52.0 - 10.0 * t) * t).sin() * (-t / 0.22).exp();
            out[i] += (thud + lp * 4.0 * (-t / 0.5).exp()) * boom * count as f32 * 0.25;
        }
    }
    echo(&mut out, &[(0.21, 0.28), (0.47, 0.16), (0.83, 0.08)]);
    normalise(drive(out, 1.8), 0.97)
}

/// A few muskets at will: the crackle of a firefight.
pub fn scatter(seed: u64) -> Vec<f32> {
    salvo(seed, 3, 0.7, 1.3, 0.0)
}

/// One rank's volley: a sharp ripple of a score of muskets.
pub fn rank_volley(seed: u64) -> Vec<f32> {
    salvo(seed, 18, 0.22, 1.9, 0.6)
}

/// A battalion's volley: hundreds of muskets in a quarter of a second, one
/// great tearing crash rolling away over the field.
pub fn volley(seed: u64) -> Vec<f32> {
    salvo(seed, 60, 0.3, 2.6, 1.0)
}

/// A gun: the blast, a deep thump, a long rumble rolling back off the hills.
pub fn cannon(seed: u64) -> Vec<f32> {
    let mut n = Noise(seed | 1);
    let len = secs(3.4);
    let (mut lp1, mut lp2, mut out) = (0.0f32, 0.0f32, Vec::with_capacity(len));
    for i in 0..len {
        let t = i as f32 / RATE as f32;
        let x = n.next();
        lp1 += (x - lp1) * 0.08;
        lp2 += (lp1 - lp2) * 0.08;
        let thump = (std::f32::consts::TAU * (44.0 - 8.0 * t.min(1.0)) * t).sin() * (-t / 0.25).exp() * 1.3;
        let body = (std::f32::consts::TAU * 72.0 * t).sin() * (-t / 0.09).exp() * 0.6;
        let blast = x * (-t / 0.02).exp() * 0.9;
        let rumble = lp2 * 7.0 * (-t / 0.9).exp();
        out.push(thump + body + blast + rumble);
    }
    echo(&mut out, &[(0.38, 0.3), (0.9, 0.18)]);
    normalise(drive(out, 2.0), 1.0)
}

/// A round shot striking the ground: a heavy thud, the spray of earth, and
/// clods pattering down.
pub fn crump(seed: u64) -> Vec<f32> {
    let mut n = Noise(seed.wrapping_mul(31) | 1);
    let len = secs(1.6);
    let (mut lp, mut hp_prev, mut out) = (0.0f32, 0.0f32, Vec::with_capacity(len));
    for i in 0..len {
        let t = i as f32 / RATE as f32;
        let x = n.next();
        lp += (x - lp) * 0.06;
        let hp = x - hp_prev;
        hp_prev = x;
        let thud = (std::f32::consts::TAU * (58.0 - 20.0 * t) * t).sin() * (-t / 0.12).exp() * 1.2;
        let spray = hp * 0.35 * (-t / 0.25).exp() * (t / 0.01).min(1.0);
        let earth = lp * 5.0 * (-t / 0.35).exp();
        out.push(thud + spray + earth);
    }
    // Clods coming down.
    for k in 0..14 {
        let at = secs(0.35 + (n.next() + 1.0) * 0.45);
        for j in 0..secs(0.02) {
            let t = j as f32 / RATE as f32;
            if let Some(o) = out.get_mut(at + j) {
                *o += n.next() * (-t / 0.004).exp() * 0.25 * (1.0 - k as f32 / 16.0);
            }
        }
    }
    normalise(drive(out, 1.6), 0.95)
}

/// graphics: thunder: a sharp crack for a near strike, then a long rolling
/// rumble that swells and fades as the sound comes in from along the bolt.
pub fn thunder(seed: u64) -> Vec<f32> {
    let mut n = Noise(seed | 1);
    let len = secs(5.5);
    let (mut lp1, mut lp2, mut lp3, mut out) = (0.0f32, 0.0f32, 0.0f32, Vec::with_capacity(len));
    let mut swell = 0.0f32;
    for i in 0..len {
        let t = i as f32 / RATE as f32;
        let x = n.next();
        lp1 += (x - lp1) * 0.05;
        lp2 += (lp1 - lp2) * 0.04;
        lp3 += (lp2 - lp3) * 0.03;
        // Rolls: slow random swells in the rumble.
        if i % 2048 == 0 {
            swell = 0.4 + 0.6 * (n.next() * 0.5 + 0.5);
        }
        let crack = x * (-t / 0.05).exp() * 0.6 + lp1 * 3.0 * (-t / 0.35).exp();
        let roll = lp3 * 22.0 * swell * (t / 0.4).min(1.0) * (-t / 1.9).exp();
        out.push(crack + roll);
    }
    normalise(out, 1.0)
}

/// One drum stroke.
fn stroke(n: &mut Noise, out: &mut [f32], at: usize, gain: f32) {
    for j in 0..secs(0.12) {
        let t = j as f32 / RATE as f32;
        let head = (std::f32::consts::TAU * 190.0 * t).sin() * (-t / 0.03).exp();
        let snare = n.next() * (-t / 0.05).exp() * 0.7;
        if let Some(o) = out.get_mut(at + j) {
            *o += (head + snare) * gain;
        }
    }
}

/// The pas de charge, a two-second loop: two beats and a roll.
pub fn drums() -> Vec<f32> {
    let mut out = vec![0.0f32; secs(2.0)];
    let mut n = Noise(77);
    for (beat, gain) in [(0.0, 1.0), (0.5, 0.8), (1.0, 1.0), (1.5, 0.8)] {
        stroke(&mut n, &mut out, secs(beat), gain);
    }
    // The roll before the next bar: quick soft strokes.
    for k in 0..8 {
        stroke(&mut n, &mut out, secs(1.62 + k as f32 * 0.045), 0.35);
    }
    normalise(out, 0.8)
}

/// The field: wind over grass, rising and falling, with birds if `birds`.
/// An eight-second loop that starts and ends silent-matched.
pub fn field(birds: bool) -> Vec<f32> {
    let len = secs(8.0);
    let mut n = Noise(4242);
    let (mut brown, mut out) = (0.0f32, Vec::with_capacity(len));
    for i in 0..len {
        let t = i as f32 / RATE as f32;
        brown = (brown + n.next() * 0.02) * 0.995;
        let gust = 0.6 + 0.4 * (std::f32::consts::TAU * t / 8.0).sin().abs();
        out.push(brown * gust);
    }
    if birds {
        for (at, f) in [(1.1, 3200.0), (1.25, 3600.0), (4.6, 2800.0), (4.72, 3300.0), (6.3, 4000.0)] {
            let s = secs(at);
            for j in 0..secs(0.09) {
                let t = j as f32 / RATE as f32;
                let chirp = (std::f32::consts::TAU * (f + 6000.0 * t) * t).sin() * (t * 11.0).sin().powi(2) * 0.04;
                if let Some(o) = out.get_mut(s + j) {
                    *o += chirp;
                }
            }
        }
    }
    normalise(out, 0.5)
}

/// A leaf of the handbook turning: a rustle of paper that swells as the
/// leaf lifts, and a soft flap as it settles.
pub fn page(seed: u64) -> Vec<f32> {
    let mut n = Noise(seed | 1);
    let len = secs(0.5);
    let (mut lo, mut hi, mut out) = (0.0f32, 0.0f32, Vec::with_capacity(len));
    for i in 0..len {
        let t = i as f32 / RATE as f32;
        let x = n.next();
        // Band-pass: the crackle of paper sits in the upper middle.
        lo += (x - lo) * 0.55;
        hi += (lo - hi) * 0.08;
        let band = lo - hi;
        let rustle = (t / 0.32).min(1.0).powi(2) * (-(t - 0.32).max(0.0) / 0.05).exp();
        let crackle = if n.next() > 0.93 { 1.6 } else { 1.0 };
        let flap = if t > 0.33 { (-(t - 0.33) / 0.025).exp() * (t * 900.0).sin() * 0.35 } else { 0.0 };
        out.push(band * rustle * crackle + flap);
    }
    normalise(out, 0.45)
}

/// The synthesised clips.
#[derive(Resource)]
pub struct Sounds {
    /// A leaf of the handbook turning.
    pub page: Handle<Clip>,
    muskets: Vec<Handle<Clip>>,
    scatters: Vec<Handle<Clip>>,
    ranks: Vec<Handle<Clip>>,
    volleys: Vec<Handle<Clip>>,
    cannons: Vec<Handle<Clip>>,
    crumps: Vec<Handle<Clip>>,
    drums: Handle<Clip>,
    day: Handle<Clip>,
    night: Handle<Clip>,
    thunder: Vec<Handle<Clip>>,
}

/// graphics: play a peal of thunder now, `vol` 0..1 (the caller delays it
/// by the distance to the strike). Nothing if muted.
pub fn play_thunder(commands: &mut Commands, sounds: &Sounds, state: &SoundState, k: usize, vol: f32) {
    if state.muted || vol < 0.02 {
        return;
    }
    commands.spawn((
        AudioPlayer(sounds.thunder[k % sounds.thunder.len()].clone()),
        PlaybackSettings { mode: PlaybackMode::Despawn, volume: Volume::Linear(vol), speed: 0.9 + (k % 5) as f32 * 0.04, ..default() },
        Voice,
    ));
}

/// What a sound is, to pick its clip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Musket,
    Scatter,
    Rank,
    Volley,
    Cannon,
    Crump,
}

impl Sounds {
    fn clip(&self, k: Kind, i: usize) -> Handle<Clip> {
        let v = match k {
            Kind::Musket => &self.muskets,
            Kind::Scatter => &self.scatters,
            Kind::Rank => &self.ranks,
            Kind::Volley => &self.volleys,
            Kind::Cannon => &self.cannons,
            Kind::Crump => &self.crumps,
        };
        v[i % v.len()].clone()
    }
}

/// Sound state: muted, and what was heard last frame.
#[derive(Resource, Default)]
pub struct SoundState {
    pub muted: bool,
    /// Sounds on their way to the camera: (real seconds left, kind, volume).
    pending: Vec<(f32, Kind, f32)>,
    /// The sim second last heard, to notice a jump back.
    heard_at: f32,
    next: usize,
}

#[derive(Component)]
struct Voice;
#[derive(Component)]
struct DrumLoop;
#[derive(Component)]
struct FieldLoop {
    day: bool,
}

pub struct SoundPlugin;

impl Plugin for SoundPlugin {
    fn build(&self, app: &mut App) {
        app.add_audio_source::<Clip>()
            .insert_resource(SoundState { muted: std::env::var("RIDGELINE_MUTE").is_ok_and(|v| v == "1"), ..default() })
            .add_systems(Startup, make_sounds)
            .add_systems(Update, (toggle_mute, shots.after(crate::GameSet::Sync), drums_and_field).run_if(resource_exists::<SimRes>));
    }
}

fn make_sounds(mut clips: ResMut<Assets<Clip>>, mut commands: Commands) {
    let mut add = |v: Vec<f32>| clips.add(Clip { samples: v.into() });
    let page = add(page(71));
    let mut set = |f: fn(u64) -> Vec<f32>, n: u64, seed: u64| (0..n).map(|k| add(f(seed + k))).collect::<Vec<_>>();
    let sounds = Sounds {
        page,
        muskets: set(musket, 5, 3),
        scatters: set(scatter, 4, 51),
        ranks: set(rank_volley, 3, 71),
        volleys: set(volley, 4, 11),
        cannons: set(cannon, 3, 31),
        crumps: set(crump, 3, 91),
        thunder: set(thunder, 3, 171),
        drums: add(drums()),
        day: add(field(true)),
        night: add(field(false)),
    };
    commands.insert_resource(sounds);
}

fn toggle_mute(keys: Res<ButtonInput<KeyCode>>, mut state: ResMut<SoundState>, mut sinks: Query<&mut AudioSink>) {
    if keys.just_pressed(KeyCode::F9) {
        state.muted = !state.muted;
        for mut s in &mut sinks {
            if state.muted {
                s.mute();
            } else {
                s.unmute();
            }
        }
    }
}

fn camera_at(cams: &Query<&GlobalTransform, With<Camera3d>>) -> Option<Vec3> {
    cams.iter().next().map(|t| t.translation())
}

/// Where a battalion is, in the scene.
fn scene(p: rl_core::V2) -> Vec3 {
    Vec3::new(p.x.to_num::<f32>(), 0.0, -p.y.to_num::<f32>())
}

/// Shots fired since last frame, and shot striking the ground, are heard
/// late by the distance (sound in sim time; the game runs at `speed`),
/// quieter further off; the loudest few at a time.
fn shots(
    time: Res<Time>,
    s: Res<SimRes>,
    sounds: Option<Res<Sounds>>,
    fire: Option<Res<crate::fire::Salvoes>>,
    origin: Option<Res<crate::Origin>>,
    mut state: ResMut<SoundState>,
    cams: Query<&GlobalTransform, With<Camera3d>>,
    voices: Query<(), With<Voice>>,
    mut commands: Commands,
) {
    let (Some(sounds), Some(fire), Some(origin)) = (sounds, fire, origin) else { return };
    let Some(cam) = camera_at(&cams) else { return };
    let sim = &s.sim;
    let speed = s.speed.max(0.01);
    let now = sim.tick as f32 / rl_sim::TICKS_PER_SEC as f32;
    // A jump back (load, replay scrub) silences what was on its way.
    if now < state.heard_at {
        state.pending.clear();
    }
    state.heard_at = now;
    let at = |p: Vec2| crate::to3(&origin, p.x, p.y, sim.world.height_f32(p.x, p.y).max(0.0) + 1.5);
    let fall = |d: f32, reach: f32| (1.0 - d / reach).clamp(0.0, 1.0).powi(2);
    for v in &fire.salvoes {
        let d = at(v.at).distance(cam);
        let (kind, reach, loud) = match v.n {
            _ if v.guns => (Kind::Cannon, 6000.0, 1.25),
            // On the word of command the muskets go together.
            n if v.mode == rl_sim::FireMode::Volley && n >= 12 => (Kind::Volley, 5000.0, 1.3),
            n if v.mode == rl_sim::FireMode::ByRank && n >= 6 => (Kind::Rank, 4500.0, 1.1),
            n if n >= 30 => (Kind::Volley, 5000.0, 1.25),
            n if n >= 8 => (Kind::Rank, 4000.0, 1.0),
            n if n >= 2 => (Kind::Scatter, 3000.0, 0.8),
            _ => (Kind::Musket, 2500.0, 0.7),
        };
        let vol = fall(d, reach) * loud;
        if vol < 0.02 {
            continue;
        }
        state.pending.push((d / SOUND_MPS / speed, kind, vol));
    }
    for m in &fire.strikes {
        let (kind, reach, loud) = match m.kind {
            rl_sim::ImpactKind::Graze => (Kind::Crump, 2500.0, 1.1),
            rl_sim::ImpactKind::Bounce => (Kind::Crump, 1500.0, 0.6),
            rl_sim::ImpactKind::Canister => (Kind::Scatter, 1200.0, 0.5),
            _ => continue,
        };
        let d = at(m.at).distance(cam);
        let vol = fall(d, reach) * loud;
        if vol < 0.02 {
            continue;
        }
        // Heard once the ball has struck, then late by the distance.
        let flight = (m.lands - now).max(0.0);
        state.pending.push(((flight + d / SOUND_MPS) / speed, kind, vol));
    }
    let dt = time.delta_secs();
    let mut due = Vec::new();
    state.pending.retain_mut(|(left, kind, vol)| {
        *left -= dt;
        if *left <= 0.0 {
            due.push((*kind, *vol));
            false
        } else {
            true
        }
    });
    // Loudest first; drop what the voices cannot carry.
    due.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut free = MAX_VOICES.saturating_sub(voices.iter().count());
    for (kind, vol) in due {
        if free == 0 || state.muted || s.paused {
            break;
        }
        free -= 1;
        state.next += 1;
        let rate = 0.92 + (state.next % 7) as f32 * 0.025;
        commands.spawn((
            AudioPlayer(sounds.clip(kind, state.next)),
            PlaybackSettings { mode: PlaybackMode::Despawn, volume: Volume::Linear(vol), speed: rate, ..default() },
            Voice,
        ));
    }
}

/// The drums beat while our foot advance in column near the camera; the
/// field plays always, birds by day.
fn drums_and_field(
    s: Res<SimRes>,
    sounds: Option<Res<Sounds>>,
    state: Res<SoundState>,
    cams: Query<&GlobalTransform, With<Camera3d>>,
    mut drum: Query<(Entity, &mut AudioSink), (With<DrumLoop>, Without<FieldLoop>)>,
    mut fields: Query<(Entity, &FieldLoop, &mut AudioSink), Without<DrumLoop>>,
    mut commands: Commands,
) {
    let Some(sounds) = sounds else { return };
    let Some(cam) = camera_at(&cams) else { return };
    let sim = &s.sim;
    let near = sim
        .bns
        .iter()
        .filter(|b| b.side == Side::French && b.kind == Arm::Infantry && b.alive > 0 && !b.aggregated)
        .filter(|b| b.formation == Formation::Column && b.dest.is_some() && b.morale < Morale::Wavering)
        .filter(|b| scene(b.pos).distance(cam) < 1500.0)
        .count();
    let drum_vol = if near == 0 || state.muted || s.paused { 0.0 } else { (0.25 + 0.08 * near as f32).min(0.6) };
    match drum.single_mut() {
        Ok((_, mut sink)) => sink.set_volume(Volume::Linear(drum_vol)),
        Err(_) if drum_vol > 0.0 => {
            commands.spawn((AudioPlayer(sounds.drums.clone()), PlaybackSettings { mode: PlaybackMode::Loop, volume: Volume::Linear(drum_vol), ..default() }, DrumLoop));
        }
        Err(_) => {}
    }
    let hour = (sim.time_of_day_s() / 3600) % 24;
    let day = (5..21).contains(&hour);
    let high = (cam.y / 2000.0).clamp(0.0, 1.0);
    let field_vol = if state.muted { 0.0 } else { 0.35 * (1.0 - 0.7 * high) };
    let mut have = false;
    for (e, f, mut sink) in &mut fields {
        if f.day != day {
            commands.entity(e).despawn();
            continue;
        }
        have = true;
        sink.set_volume(Volume::Linear(field_vol));
    }
    if !have {
        let clip = if day { sounds.day.clone() } else { sounds.night.clone() };
        commands.spawn((AudioPlayer(clip), PlaybackSettings { mode: PlaybackMode::Loop, volume: Volume::Linear(field_vol), ..default() }, FieldLoop { day }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clips_are_sound() {
        for (name, v, len) in [
            ("musket", musket(3), 0.45),
            ("scatter", scatter(3), 1.3),
            ("rank", rank_volley(3), 1.9),
            ("volley", volley(3), 2.6),
            ("cannon", cannon(3), 3.4),
            ("crump", crump(3), 1.6),
            ("drums", drums(), 2.0),
            ("field", field(true), 8.0),
            ("page", page(3), 0.5),
            ("thunder", thunder(3), 5.5),
        ] {
            assert_eq!(v.len(), secs(len), "{name} length");
            assert!(v.iter().all(|x| x.is_finite() && x.abs() <= 1.0), "{name} in range");
            let rms = (v.iter().map(|x| x * x).sum::<f32>() / v.len() as f32).sqrt();
            assert!(rms > 0.01, "{name} is not silent ({rms})");
        }
        // A gun is lower than a volley: more of its energy in slow swings.
        let zc = |v: &[f32]| v.windows(2).filter(|w| (w[0] < 0.0) != (w[1] < 0.0)).count() as f32 / v.len() as f32;
        assert!(zc(&cannon(3)) < zc(&volley(3)) * 0.5);
    }

    /// `RIDGELINE_DUMP_SOUNDS=dir cargo test -p rl_game sound` writes the
    /// clips as WAV files to listen to.
    #[test]
    fn dump_clips_when_asked() {
        let Ok(dir) = std::env::var("RIDGELINE_DUMP_SOUNDS") else { return };
        std::fs::create_dir_all(&dir).unwrap();
        for (name, v) in [
            ("musket", musket(3)),
            ("scatter", scatter(51)),
            ("rank", rank_volley(71)),
            ("volley", volley(11)),
            ("cannon", cannon(31)),
            ("crump", crump(91)),
            ("drums", drums()),
            ("field_day", field(true)),
            ("page", page(71)),
        ] {
            let mut b = Vec::new();
            let data = (v.len() * 2) as u32;
            b.extend_from_slice(b"RIFF");
            b.extend_from_slice(&(36 + data).to_le_bytes());
            b.extend_from_slice(b"WAVEfmt ");
            b.extend_from_slice(&16u32.to_le_bytes());
            b.extend_from_slice(&1u16.to_le_bytes());
            b.extend_from_slice(&1u16.to_le_bytes());
            b.extend_from_slice(&RATE.to_le_bytes());
            b.extend_from_slice(&(RATE * 2).to_le_bytes());
            b.extend_from_slice(&2u16.to_le_bytes());
            b.extend_from_slice(&16u16.to_le_bytes());
            b.extend_from_slice(b"data");
            b.extend_from_slice(&data.to_le_bytes());
            for x in v {
                b.extend_from_slice(&((x.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
            }
            std::fs::write(format!("{dir}/{name}.wav"), b).unwrap();
        }
    }
}
