//! The HUD: a staff officer's papers laid over the living miniature.
//!
//! Panels (each its own module):
//! - `topbar`: the day and hour, time compression, each army's standing
//!   strength, wind and smoke, and on campaign the purse and towns.
//! - `roster`: the order of battle, one row per unit of ours. Click selects
//!   (Shift adds), a double click flies the camera there.
//! - `card`: the selected unit (or units) in detail, and the order buttons.
//!   Buttons that need a place (march, attack, hold, charge, guns, road) ask
//!   for a click on the ground; right-click or Esc cancels.
//! - `dispatches`: the event log, order feedback (what was sent, by courier
//!   or at once, and refusals in plain words) and pings on the ground.
//! - `minimap`: the survey of the island with our units, the enemy as
//!   reported, towns and the camera's view. Click or drag to look there.
//! - `tooltip`: what is under the cursor, on the HUD or on the field.
//! - `doctrine`: the School of War (Y), one research-tree tab per doctrine
//!   tree, and a town's works (P), as sheets.
//! - `outcome`: the victory or defeat sheet.
//! - `help`: the keys (F1).
//!
//! The HUD only reads the sim. Its buttons act by pressing the same keys the
//! player would (so there is one code path per order), or by writing the
//! same [`crate::sim_bridge::Order`] messages.

mod army;
mod campaign_map;
mod card;
mod dispatches;
mod doctrine;
mod help;
mod hints;
mod minimap;
mod outcome;
mod overlay_bar;
pub mod papermap;
mod pause;
pub mod screens;
mod roster;
pub mod settings;
pub mod theme;
mod tooltip;
pub mod widgets;
mod toolbar;
mod topbar;

pub use theme::HudFonts;

use crate::{AppState, GameSet, camera::CamRig, command_ui::Selection, sim_bridge::SimRes};
use bevy::{
    picking::{PickingSystems, events::PointerClick, hover::HoverMap, pointer::PointerId},
    prelude::*,
};

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<HudPointer>()
            .init_resource::<Notice>()
            .add_systems(Startup, theme::load_fonts.run_if(not(resource_exists::<HudFonts>)))
            .add_systems(PreUpdate, pointer.after(PickingSystems::Last).run_if(in_state(AppState::Battle)))
            .add_systems(Update, fly_camera.in_set(GameSet::Present).before(crate::camera::camera_control))
            .add_observer(on_action)
            .add_plugins((
                topbar::plugin,
                roster::plugin,
                card::plugin,
                dispatches::plugin,
                minimap::plugin,
                tooltip::plugin,
                doctrine::plugin,
                outcome::plugin,
                help::plugin,
                overlay_bar::plugin,
                hints::plugin,
            ))
            .add_plugins((widgets::plugin, screens::plugin, pause::plugin, army::plugin, campaign_map::plugin, settings::plugin, toolbar::plugin));
    }
}

/// What the pointer is doing with respect to the HUD this frame. Input
/// systems that act on mouse clicks check it so that a click on a panel is
/// not also an order on the ground beneath it.
#[derive(Resource, Default)]
pub struct HudPointer {
    /// The mouse is over a HUD panel.
    pub over_ui: bool,
    /// Left click this frame belongs to the HUD (a panel, or the end of a
    /// targeting pick): don't select or place with it.
    pub block_left: bool,
    /// Right click this frame belongs to the HUD (it cancelled a pick).
    pub block_right: bool,
    /// An order button is waiting for a point on the ground.
    pub targeting: Option<Pick>,
    /// Keys to press for the player next frame (from buttons), and those to
    /// let go of.
    press: Vec<KeyCode>,
    held: Vec<KeyCode>,
    right_held: bool,
    press_right: bool,
    /// Fly the camera to this point (world metres).
    pub fly_to: Option<Vec2>,
    /// polish: the "until news" button was clicked this frame.
    pub hurry: bool,
}

impl HudPointer {
    /// Press a key on the player's behalf, as if typed.
    pub fn press(&mut self, k: KeyCode) {
        self.press.push(k);
    }
}

/// polish: a word for the player from the client itself (an order that
/// found no one to obey it), shown as a refused slip.
#[derive(Resource, Default)]
pub struct Notice(pub Option<String>);

/// An order that needs a point: the key it stands for (None: march, the
/// right-click order) and the words for the prompt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pick {
    pub key: Option<KeyCode>,
    pub prompt: &'static str,
}

/// A HUD control. Clicking it does this.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Press this key.
    Key(KeyCode),
    /// Ask for a point, then act as this pick.
    Pick(Pick),
    /// polish: run the clock flat out until the next dispatch.
    Hurry,
}

/// A hover tip for a HUD element (the tooltip shows the nearest one up the
/// tree from what the pointer is over).
#[derive(Component, Default, Clone)]
pub struct Tip(pub String);

/// The lore entry a HUD element explains (see `crate::lore`). The tooltip
/// adds the entry's tip, and, if the pointer rests, how it works and a note
/// on the period; a right-click opens the handbook there.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lore(pub &'static str);

/// The live unit under a point on the field that the player is shown, if
/// any (nearest wins).
pub fn unit_at(s: &crate::sim_bridge::SimRes, x: f32, y: f32) -> Option<&rl_sim::Battalion> {
    let p = Vec2::new(x, y);
    s.sim
        .bns
        .iter()
        .filter(|b| b.alive > 0 && s.shown(b.id))
        .map(|b| {
            let reach = (b.slots.line_frontage().to_num::<f32>() / 2.0).max(30.0);
            (b, Vec2::from(b.pos.to_f32()).distance(p), reach)
        })
        .filter(|&(_, d, reach)| d < reach)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(b, ..)| b)
}

fn on_action(mut click: On<PointerClick>, actions: Query<&Action>, mut hp: ResMut<HudPointer>) {
    let Ok(&action) = actions.get(click.entity) else {
        return;
    };
    click.propagate(false);
    match action {
        Action::Key(k) => hp.press(k),
        Action::Pick(p) => hp.targeting = if hp.targeting == Some(p) { None } else { Some(p) },
        Action::Hurry => hp.hurry = true,
    }
}

/// After picking: is the mouse on the HUD, and does a pending pick end with
/// this click? Then press any keys the HUD asked for.
pub(super) fn pointer(
    hover: Res<HoverMap>,
    nodes: Query<(), With<Node>>,
    mut hp: ResMut<HudPointer>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
) {
    let hp = &mut *hp;
    for k in hp.held.drain(..) {
        keys.release(k);
    }
    if hp.right_held {
        mouse.release(MouseButton::Right);
        hp.right_held = false;
    }
    hp.over_ui = hover.get(&PointerId::Mouse).is_some_and(|m| m.keys().any(|e| nodes.contains(*e)));
    hp.block_left = hp.over_ui;
    hp.block_right = hp.over_ui;
    if let Some(pick) = hp.targeting {
        if mouse.just_pressed(MouseButton::Right) || keys.just_pressed(KeyCode::Escape) {
            hp.targeting = None;
            hp.block_right = true;
        } else if mouse.just_pressed(MouseButton::Left) && !hp.over_ui {
            match pick.key {
                Some(k) => hp.press.push(k),
                None => hp.press_right = true,
            }
            hp.block_left = true;
            let shift = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
            if !shift || pick.key.is_none() {
                hp.targeting = None;
            }
        }
    }
    for k in hp.press.drain(..) {
        keys.press(k);
        hp.held.push(k);
    }
    if hp.press_right {
        mouse.press(MouseButton::Right);
        hp.press_right = false;
        hp.right_held = true;
    }
}

/// Ease the camera toward `fly_to`; any pan key takes over.
fn fly_camera(time: Res<Time>, keys: Res<ButtonInput<KeyCode>>, mut hp: ResMut<HudPointer>, mut rig: ResMut<CamRig>) {
    let Some(to) = hp.fly_to else { return };
    let pan =
        [KeyCode::KeyW, KeyCode::KeyA, KeyCode::KeyS, KeyCode::KeyD, KeyCode::ArrowUp, KeyCode::ArrowDown, KeyCode::ArrowLeft, KeyCode::ArrowRight];
    if keys.any_pressed(pan) {
        hp.fly_to = None;
        return;
    }
    let k = 1.0 - (-7.0 * time.delta_secs()).exp();
    rig.focus = rig.focus.lerp(to, k);
    if rig.focus.distance(to) < 1.0 {
        rig.focus = to;
        hp.fly_to = None;
    }
}

/// Select a unit from the HUD: Shift toggles it in the selection.
pub fn select_from_hud(sel: &mut Selection, id: u32, shift: bool) {
    if shift {
        if let Some(i) = sel.units.iter().position(|&u| u == id) {
            sel.units.remove(i);
        } else {
            sel.units.push(id);
        }
    } else {
        sel.units = vec![id];
    }
}

/// Where a unit is, for flying the camera there.
pub fn unit_pos(s: &SimRes, id: u32) -> Option<Vec2> {
    s.sim.bns.get(id as usize).map(|b| Vec2::from(b.pos.to_f32()))
}

/// Show or hide a node.
pub fn show(node: &mut Mut<Node>, on: bool) {
    let d = if on { Display::Flex } else { Display::None };
    if node.display != d {
        node.display = d;
    }
}

/// Set text only when it changed (keeps layout from re-running every frame).
pub fn set_text(t: &mut Mut<Text>, s: &str) {
    if t.0 != s {
        t.0.clear();
        t.0.push_str(s);
    }
}
