//! The build's version, shown in a corner of the window on every screen and in
//! the window title, so a bug report can say exactly which build it was.
//!
//! The text is `v0.1.0 · 1a2b3c4d`: the workspace version from Cargo.toml and
//! the git commit (`-dirty` if built with uncommitted changes), stamped by
//! `build.rs`. `ridgeline-game --version` prints the same and exits.

use crate::{Launch, hud::HudFonts, hud::theme::label};
use bevy::prelude::*;

/// Crate version from Cargo.toml.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Short git commit the build came from, `-dirty` if the tree had changes.
pub const GIT: &str = env!("RIDGELINE_GIT");

/// `v0.1.0 · 1a2b3c4d`, as shown in the window.
pub fn version_string() -> String {
    format!("v{VERSION} · {GIT}")
}

pub struct VersionPlugin;

impl Plugin for VersionPlugin {
    fn build(&self, app: &mut App) {
        // PostStartup: the HUD fonts are loaded in Startup.
        app.add_systems(PostStartup, (spawn_label, set_title));
    }
}

/// Marks the version label.
#[derive(Component)]
pub struct VersionLabel;

fn spawn_label(mut commands: Commands, fonts: Res<HudFonts>, launch: Option<Res<Launch>>) {
    info!("Ridgeline {}", version_string());
    commands.spawn((
        label(&fonts.body, version_string(), 14.0, Color::srgba(0.95, 0.92, 0.84, 0.85)),
        TextShadow { offset: Vec2::splat(1.0), color: Color::srgba(0.0, 0.0, 0.0, 0.75) },
        // ui: the bottom-left corner is free on every screen; the minimap and
        // keys tab are on the right and the unit card is centred.
        Node { position_type: PositionType::Absolute, bottom: px(2), left: px(6), ..default() },
        // Above every panel, so it can always be read off a screenshot.
        GlobalZIndex(2000),
        Pickable::IGNORE,
        if launch.is_some_and(|l| l.no_hud) { Visibility::Hidden } else { Visibility::Inherited },
        VersionLabel,
        Name::new("hud: version"),
    ));
}

fn set_title(mut windows: Query<&mut Window, With<bevy::window::PrimaryWindow>>) {
    for mut w in &mut windows {
        w.title = format!("Ridgeline {}", version_string());
    }
}
