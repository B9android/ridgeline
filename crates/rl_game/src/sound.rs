//! M10: the sound of the field. Musketry, guns, drums and the field itself,
//! all synthesised at start-up (no sound files): a musket's crack and the
//! roll of a volley, the thump and rumble of a gun, a drum beating the pas
//! de charge, and wind over the grass with birds by day.
//!
//! What is heard follows the sim: a battalion or battery that fired this
//! frame is heard from where the camera is, quieter with distance and late
//! by the speed of sound; drums beat while our foot advance in column near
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
const MAX_VOICES: usize = 14;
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

/// One musket: a sharp crack and a short, duller tail.
pub fn musket(seed: u64) -> Vec<f32> {
    let mut n = Noise(seed | 1);
    let len = secs(0.45);
    let (mut lp, mut out) = (0.0f32, Vec::with_capacity(len));
    for i in 0..len {
        let t = i as f32 / RATE as f32;
        let x = n.next();
        lp += (x - lp) * 0.25;
        let crack = x * (-t / 0.006).exp();
        let tail = lp * 0.6 * (-t / 0.09).exp();
        out.push(crack + tail);
    }
    normalise(out, 0.9)
}

/// A volley: a battalion's muskets going off over about half a second,
/// then the echo rolling away.
pub fn volley(seed: u64) -> Vec<f32> {
    let mut out = vec![0.0f32; secs(1.8)];
    let mut n = Noise(seed.wrapping_mul(0x9E37_79B9) | 1);
    for k in 0..40u64 {
        let start = secs(((n.next() + 1.0) * 0.5).powi(2) * 0.55);
        let m = musket(seed.wrapping_add(k * 7919));
        let gain = 0.5 + 0.5 * (n.next() + 1.0) * 0.5;
        for (j, s) in m.iter().enumerate() {
            if let Some(o) = out.get_mut(start + j) {
                *o += s * gain;
            }
        }
    }
    // Echo off the hills.
    let d = secs(0.23);
    for i in d..out.len() {
        out[i] += out[i - d] * 0.25;
    }
    normalise(out, 0.95)
}

/// A gun: a low thump and a long rumble.
pub fn cannon(seed: u64) -> Vec<f32> {
    let mut n = Noise(seed | 1);
    let len = secs(2.4);
    let (mut lp1, mut lp2, mut out) = (0.0f32, 0.0f32, Vec::with_capacity(len));
    for i in 0..len {
        let t = i as f32 / RATE as f32;
        let x = n.next();
        lp1 += (x - lp1) * 0.08;
        lp2 += (lp1 - lp2) * 0.08;
        let thump = (std::f32::consts::TAU * 48.0 * t).sin() * (-t / 0.18).exp();
        let blast = x * (-t / 0.015).exp() * 0.5;
        let rumble = lp2 * 6.0 * (-t / 0.7).exp();
        out.push(thump + blast + rumble);
    }
    normalise(out, 1.0)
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

/// The synthesised clips.
#[derive(Resource)]
pub struct Sounds {
    volleys: Vec<Handle<Clip>>,
    cannons: Vec<Handle<Clip>>,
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

/// Sound state: muted, and what was heard last frame.
#[derive(Resource, Default)]
pub struct SoundState {
    pub muted: bool,
    /// The tick up to which shots have been heard.
    heard_to: u64,
    /// Shots waiting for their sound to arrive: (real seconds left, kind, volume).
    pending: Vec<(f32, bool, f32)>,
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
            .add_systems(Update, (toggle_mute, shots, drums_and_field).run_if(resource_exists::<SimRes>));
    }
}

fn make_sounds(mut clips: ResMut<Assets<Clip>>, mut commands: Commands) {
    let mut add = |v: Vec<f32>| clips.add(Clip { samples: v.into() });
    let volleys = (0..4u64).map(|k| add(volley(11 + k))).collect();
    let cannons = (0..3u64).map(|k| add(cannon(31 + k))).collect();
    let thunder = (0..3u64).map(|k| add(thunder(71 + k))).collect();
    let sounds = Sounds { volleys, cannons, drums: add(drums()), day: add(field(true)), night: add(field(false)), thunder };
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

/// Shots fired since last frame are heard, late by the distance, quieter
/// further off; a few voices at most.
fn shots(
    time: Res<Time>,
    s: Res<SimRes>,
    sounds: Option<Res<Sounds>>,
    mut state: ResMut<SoundState>,
    cams: Query<&GlobalTransform, With<Camera3d>>,
    voices: Query<(), With<Voice>>,
    mut commands: Commands,
) {
    let Some(sounds) = sounds else { return };
    let Some(cam) = camera_at(&cams) else { return };
    let sim = &s.sim;
    let speed = s.speed.max(0.01);
    // A jump back (load, replay scrub) restarts the count.
    if sim.tick < state.heard_to || sim.tick > state.heard_to + 4 * 60 * 4 {
        state.heard_to = sim.tick;
        state.pending.clear();
    }
    let from = state.heard_to;
    for b in sim.bns.iter().filter(|b| b.alive > 0 && b.volley_tick > from && b.volley_tick <= sim.tick) {
        let p = scene(b.pos);
        let d = p.distance(cam);
        let vol = (1.0 - d / 4000.0).clamp(0.0, 1.0).powi(2);
        if vol < 0.02 {
            continue;
        }
        // Sound travels in sim time; the game runs at `speed`.
        let delay = d / SOUND_MPS / speed;
        state.pending.push((delay, b.kind == Arm::Artillery, vol));
    }
    state.heard_to = sim.tick;
    let dt = time.delta_secs();
    let mut due = Vec::new();
    state.pending.retain_mut(|(left, guns, vol)| {
        *left -= dt;
        if *left <= 0.0 {
            due.push((*guns, *vol));
            false
        } else {
            true
        }
    });
    // Loudest first; drop what the voices cannot carry.
    due.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut free = MAX_VOICES.saturating_sub(voices.iter().count());
    for (guns, vol) in due {
        if free == 0 || state.muted || s.paused {
            break;
        }
        free -= 1;
        state.next += 1;
        let clip = if guns { sounds.cannons[state.next % sounds.cannons.len()].clone() } else { sounds.volleys[state.next % sounds.volleys.len()].clone() };
        let rate = 0.92 + (state.next % 7) as f32 * 0.025;
        commands.spawn((
            AudioPlayer(clip),
            PlaybackSettings { mode: PlaybackMode::Despawn, volume: Volume::Linear(vol * if guns { 1.0 } else { 0.7 }), speed: rate, ..default() },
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
            ("volley", volley(3), 1.8),
            ("cannon", cannon(3), 2.4),
            ("drums", drums(), 2.0),
            ("field", field(true), 8.0),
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
        for (name, v) in [("volley", volley(11)), ("cannon", cannon(31)), ("drums", drums()), ("field_day", field(true))] {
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
