//! Mouse first: a strip of paper tabs in the lower left for everything that
//! otherwise needed a key (the book of orders, the army, the campaign map,
//! doctrine), and the camera on the mouse: push the pointer to a window edge
//! to pan, hold the middle button and drag to turn and tilt, the wheel to
//! zoom. The keys still work for those who like them.

use super::{
    HudFonts, HudPointer, Tip,
    screens::Screen,
    widgets::{PaperButton, button_with},
};
use crate::{AppState, GameSet, camera::CamRig, command_ui::Menu, sim_bridge::SimRes};
use bevy::{input::mouse::AccumulatedMouseMotion, picking::events::PointerClick, prelude::*, window::PrimaryWindow};

pub fn plugin(app: &mut App) {
    app.add_systems(OnEnter(AppState::Battle), setup)
        .add_systems(Update, (show_map_tab, mouse_camera.before(crate::camera::camera_control)).in_set(GameSet::Present))
        .add_observer(on_click);
}

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
enum Tab {
    Book,
    Army,
    Map,
    Doctrine,
}

fn setup(mut commands: Commands, fonts: Res<HudFonts>) {
    let f = &*fonts;
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: px(8),
                bottom: px(8),
                flex_direction: FlexDirection::Row,
                column_gap: px(4),
                ..default()
            },
            Name::new("hud: tabs"),
        ))
        .with_children(|r| {
            for (tab, text, tip) in [
                (Tab::Book, "Orders", "The book of orders: save, load, settings, leave (Esc)"),
                (Tab::Army, "Army", "Every regiment: rename, and on campaign raise new ones (N)"),
                (Tab::Map, "Map", "The campaign map: the whole island and the war (C)"),
                (Tab::Doctrine, "Doctrine", "Doctrine and drill: the tree, and on campaign adopt (Y)"),
            ] {
                let e = button_with(
                    r,
                    &f.title,
                    text,
                    15.0,
                    PaperButton::default(),
                    Node { box_sizing: BoxSizing::BorderBox, ..default() },
                    (tab, Tip(tip.into())),
                );
                r.commands_mut().entity(e).insert(BoxShadow::new(Color::srgba(0.0, 0.0, 0.0, 0.35), px(0), px(2), px(0), px(6)));
            }
        });
}

/// The map tab is for campaigns.
fn show_map_tab(s: Res<SimRes>, mut tabs: Query<(&Tab, &mut Node)>) {
    for (t, mut n) in &mut tabs {
        if *t == Tab::Map {
            super::show(&mut n, s.sim.campaign.is_some());
        }
    }
}

fn on_click(mut click: On<PointerClick>, tabs: Query<&Tab>, mut screen: ResMut<Screen>, mut menu: ResMut<Menu>) {
    let Ok(&tab) = tabs.get(click.entity) else { return };
    click.propagate(false);
    let want = match tab {
        Tab::Book => Screen::Pause,
        Tab::Army => Screen::Army,
        Tab::Map => Screen::Map,
        Tab::Doctrine => {
            *screen = Screen::None;
            *menu = if *menu == Menu::Doctrine { Menu::None } else { Menu::Doctrine };
            return;
        }
    };
    *menu = Menu::None;
    *screen = if *screen == want { Screen::None } else { want };
}

/// Edge panning and middle-button turning.
fn mouse_camera(
    time: Res<Time>,
    mouse: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    windows: Query<&Window, With<PrimaryWindow>>,
    screen: Res<Screen>,
    mut hp: ResMut<HudPointer>,
    mut rig: ResMut<CamRig>,
) {
    if *screen != Screen::None {
        return;
    }
    if mouse.pressed(MouseButton::Middle) {
        let d = motion.delta;
        rig.yaw -= d.x * 0.005;
        rig.pitch = (rig.pitch + d.y * 0.004).clamp(0.12, 1.45);
        return;
    }
    let Ok(w) = windows.single() else { return };
    if !w.focused {
        return;
    }
    let Some(c) = w.cursor_position() else { return };
    // Within a few pixels of the edge: panels keep 8 px clear, so this
    // never fights a click on one.
    const EDGE: f32 = 4.0;
    let mut pan = Vec2::ZERO;
    if c.x <= EDGE {
        pan.x -= 1.0;
    }
    if c.x >= w.width() - EDGE {
        pan.x += 1.0;
    }
    if c.y <= EDGE {
        pan.y += 1.0;
    }
    if c.y >= w.height() - EDGE {
        pan.y -= 1.0;
    }
    if pan == Vec2::ZERO {
        return;
    }
    hp.fly_to = None;
    let fwd = Vec2::new(rig.yaw.cos(), rig.yaw.sin());
    let right = Vec2::new(fwd.y, -fwd.x);
    let speed = rig.dist * 0.9 * time.delta_secs();
    let step = (fwd * pan.y + right * pan.x) * speed;
    rig.focus += step;
}
