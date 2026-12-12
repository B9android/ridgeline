//! `--script file`: play the game from a script, for play-testing headless
//! (under `xvfb-run` with a software renderer) and for regression shots of
//! whole interactions, not only still frames.
//!
//! A script is one step per line, `<frame> <what> [args]`, frames counted
//! from the first frame of the battle (`#` starts a comment):
//!
//! ```text
//! 30  move 800 450        # the mouse to this window point (logical px)
//! 31  click left          # press and release a button where the mouse is
//! 31  click right 900 500 # ... after moving there
//! 32  press left          # hold a button down (drags), until `release`
//! 40  key Tab             # press and release a key (next frame)
//! 40  down ShiftLeft      # hold a key until `up`
//! 50  up ShiftLeft
//! 60  wheel -3            # turn the mouse wheel (lines; + zooms in)
//! 90  shot out/a.png      # save a screenshot
//! 95  state               # print the clock, speed, selection, camera
//! 200 exit
//! ```
//!
//! Input goes in as the same window messages the OS would send, so the
//! HUD's picking, `ButtonInput` and every input system see it exactly as
//! they would see a player.

use crate::{AppState, Launch, camera::CamRig, command_ui::Selection, sim_bridge::SimRes};
use bevy::{
    input::{
        ButtonState,
        keyboard::{Key, KeyboardInput},
        mouse::{MouseButtonInput, MouseScrollUnit, MouseWheel},
        touch::TouchPhase,
    },
    prelude::*,
    render::view::screenshot::{Screenshot, save_to_disk},
    window::{CursorMoved, PrimaryWindow, WindowEvent},
};

pub struct PlaytestPlugin;

impl Plugin for PlaytestPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Script>().add_systems(Startup, load).add_systems(First, run.run_if(in_state(AppState::Battle)));
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Step {
    Move(Vec2),
    Click(MouseButton),
    Press(MouseButton),
    Release(MouseButton),
    Key(KeyCode),
    Down(KeyCode),
    Up(KeyCode),
    Wheel(f32),
    Shot(String),
    State,
    Exit,
}

#[derive(Resource, Default)]
struct Script {
    steps: Vec<(u32, Step)>,
    frame: u32,
    /// Keys and buttons pressed last frame, to let go of this frame.
    release_keys: Vec<KeyCode>,
    release_buttons: Vec<MouseButton>,
}

/// Key names as Bevy spells them (`KeyA`, `Digit1`, `Tab`, `F5`...).
pub fn key_named(name: &str) -> Option<KeyCode> {
    use KeyCode::*;
    if let Some(c) = name.strip_prefix("Key").and_then(|s| s.chars().next()).filter(|_| name.len() == 4) {
        const L: [KeyCode; 26] = [
            KeyA, KeyB, KeyC, KeyD, KeyE, KeyF, KeyG, KeyH, KeyI, KeyJ, KeyK, KeyL, KeyM, KeyN, KeyO, KeyP, KeyQ, KeyR, KeyS, KeyT, KeyU,
            KeyV, KeyW, KeyX, KeyY, KeyZ,
        ];
        return c.is_ascii_uppercase().then(|| L[(c as u8 - b'A') as usize]);
    }
    if let Some(d) = name.strip_prefix("Digit").and_then(|s| s.parse::<usize>().ok()) {
        return [Digit0, Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9].get(d).copied();
    }
    if let Some(n) = name.strip_prefix('F').and_then(|s| s.parse::<usize>().ok()) {
        return [F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12].get(n.wrapping_sub(1)).copied();
    }
    Some(match name {
        "Tab" => Tab,
        "Space" => Space,
        "Escape" => Escape,
        "Enter" => Enter,
        "Backspace" => Backspace,
        "Equal" => Equal,
        "Minus" => Minus,
        "Period" => Period,
        "Comma" => Comma,
        "Backquote" => Backquote,
        "Home" => Home,
        "End" => End,
        "BracketLeft" => BracketLeft,
        "BracketRight" => BracketRight,
        "ShiftLeft" => ShiftLeft,
        "ShiftRight" => ShiftRight,
        "ControlLeft" => ControlLeft,
        "ControlRight" => ControlRight,
        "AltLeft" => AltLeft,
        "ArrowUp" => ArrowUp,
        "ArrowDown" => ArrowDown,
        "ArrowLeft" => ArrowLeft,
        "ArrowRight" => ArrowRight,
        _ => return None,
    })
}

fn parse(text: &str) -> Result<Vec<(u32, Step)>, String> {
    let mut out = vec![];
    for (n, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let w: Vec<&str> = line.split_whitespace().collect();
        let bad = || format!("script line {}: {line}", n + 1);
        let frame: u32 = w[0].parse().map_err(|_| bad())?;
        let f = |i: usize| w.get(i).and_then(|s| s.parse::<f32>().ok()).ok_or_else(bad);
        let key = |i: usize| w.get(i).and_then(|s| key_named(s)).ok_or_else(bad);
        match *w.get(1).ok_or_else(bad)? {
            "move" => out.push((frame, Step::Move(Vec2::new(f(2)?, f(3)?)))),
            "click" => {
                let b = match w.get(2).copied() {
                    Some("right") => MouseButton::Right,
                    Some("middle") => MouseButton::Middle,
                    _ => MouseButton::Left,
                };
                if w.len() >= 5 {
                    out.push((frame, Step::Move(Vec2::new(f(3)?, f(4)?))));
                }
                out.push((frame, Step::Click(b)));
            }
            "press" | "release" => {
                let b = match w.get(2).copied() {
                    Some("right") => MouseButton::Right,
                    Some("middle") => MouseButton::Middle,
                    _ => MouseButton::Left,
                };
                out.push((frame, if w[1] == "press" { Step::Press(b) } else { Step::Release(b) }));
            }
            "key" => out.push((frame, Step::Key(key(2)?))),
            "down" => out.push((frame, Step::Down(key(2)?))),
            "up" => out.push((frame, Step::Up(key(2)?))),
            "wheel" => out.push((frame, Step::Wheel(f(2)?))),
            "shot" => out.push((frame, Step::Shot(w.get(2).ok_or_else(bad)?.to_string()))),
            "state" => out.push((frame, Step::State)),
            "exit" => out.push((frame, Step::Exit)),
            _ => return Err(bad()),
        }
    }
    out.sort_by_key(|(f, _)| *f);
    Ok(out)
}

fn load(launch: Res<Launch>, mut script: ResMut<Script>) {
    let Some(path) = &launch.script else { return };
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("--script {path}: {e}"));
    script.steps = parse(&text).unwrap_or_else(|e| panic!("{e}"));
}

fn key_msg(key_code: KeyCode, state: ButtonState, window: Entity) -> KeyboardInput {
    KeyboardInput { key_code, logical_key: Key::Unidentified(bevy::input::keyboard::NativeKey::Unidentified), state, text: None, repeat: false, window }
}

fn run(
    mut script: ResMut<Script>,
    mut windows: Query<(Entity, &mut Window), With<PrimaryWindow>>,
    mut keys: MessageWriter<KeyboardInput>,
    mut buttons: MessageWriter<MouseButtonInput>,
    mut moved: MessageWriter<CursorMoved>,
    mut wheel: MessageWriter<MouseWheel>,
    mut events: MessageWriter<WindowEvent>,
    mut commands: Commands,
    mut exit: MessageWriter<AppExit>,
    s: Option<Res<SimRes>>,
    rig: Option<Res<CamRig>>,
    sel: Option<Res<Selection>>,
) {
    if script.steps.is_empty() {
        return;
    }
    let Ok((window, mut win)) = windows.single_mut() else { return };
    for k in std::mem::take(&mut script.release_keys) {
        keys.write(key_msg(k, ButtonState::Released, window));
    }
    // Picking reads the combined `WindowEvent` stream; the input resources
    // read the specific messages. The OS sends both, and so do we.
    let button = |events: &mut MessageWriter<WindowEvent>, buttons: &mut MessageWriter<MouseButtonInput>, b: MouseButton, state: ButtonState| {
        let m = MouseButtonInput { button: b, state, window };
        events.write(WindowEvent::MouseButtonInput(m));
        buttons.write(m);
    };
    for b in std::mem::take(&mut script.release_buttons) {
        button(&mut events, &mut buttons, b, ButtonState::Released);
    }
    script.frame += 1;
    let now = script.frame;
    let due: Vec<Step> = script.steps.iter().filter(|(f, _)| *f == now).map(|(_, s)| s.clone()).collect();
    for step in due {
        match step {
            Step::Move(p) => {
                let delta = win.cursor_position().map(|q| p - q);
                win.set_cursor_position(Some(p));
                let m = CursorMoved { window, position: p, delta };
                events.write(WindowEvent::CursorMoved(m.clone()));
                moved.write(m);
            }
            Step::Click(b) => {
                button(&mut events, &mut buttons, b, ButtonState::Pressed);
                script.release_buttons.push(b);
            }
            Step::Press(b) => button(&mut events, &mut buttons, b, ButtonState::Pressed),
            Step::Release(b) => button(&mut events, &mut buttons, b, ButtonState::Released),
            Step::Key(k) => {
                keys.write(key_msg(k, ButtonState::Pressed, window));
                script.release_keys.push(k);
            }
            Step::Down(k) => {
                keys.write(key_msg(k, ButtonState::Pressed, window));
            }
            Step::Up(k) => {
                keys.write(key_msg(k, ButtonState::Released, window));
            }
            Step::Wheel(y) => {
                let m = MouseWheel { unit: MouseScrollUnit::Line, x: 0.0, y, window, phase: TouchPhase::Moved };
                events.write(WindowEvent::MouseWheel(m));
                wheel.write(m);
            }
            Step::Shot(path) => {
                commands.spawn(Screenshot::primary_window()).observe(save_to_disk(path));
            }
            Step::State => {
                if let (Some(s), Some(rig), Some(sel)) = (&s, &rig, &sel) {
                    println!(
                        "playtest frame {now}: tick {} ({}), speed x{} (keeping x{:.1}){}, selected {:?}, camera at ({:.0}, {:.0}) dist {:.0}",
                        s.sim.tick,
                        crate::hud::theme::hm(s.sim.time_of_day_s()),
                        s.speed,
                        s.effective,
                        if s.paused { ", paused" } else { "" },
                        sel.units,
                        rig.focus.x,
                        rig.focus.y,
                        rig.dist,
                    );
                }
            }
            Step::Exit => {
                exit.write(AppExit::Success);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_read() {
        let s = parse("10 key Tab # all\n\n12 click right 800 450\n5 wheel -2\n20 shot a.png").unwrap();
        assert_eq!(s[0], (5, Step::Wheel(-2.0)));
        assert_eq!(s[1], (10, Step::Key(KeyCode::Tab)));
        assert_eq!(s[2], (12, Step::Move(Vec2::new(800.0, 450.0))));
        assert_eq!(s[3], (12, Step::Click(MouseButton::Right)));
        assert!(parse("x key Tab").is_err());
        assert_eq!(key_named("KeyQ"), Some(KeyCode::KeyQ));
        assert_eq!(key_named("F5"), Some(KeyCode::F5));
        assert_eq!(key_named("Digit3"), Some(KeyCode::Digit3));
    }
}
