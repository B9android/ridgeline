//! The HUD scales with the window, so the papers read the same at 720p and
//! at 4K: 1.0 at 1080 lines (the size it was drawn for), never below 0.8
//! (so the panels fit side by side at 1280 x 720). The player's "size of
//! the papers" (book of orders) multiplies it, and is kept between runs.

use crate::saves;
use bevy::{prelude::*, window::PrimaryWindow};

pub struct ScalePlugin;

impl Plugin for ScalePlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(PaperSize(read())).add_systems(Update, apply);
    }
}

/// The player's choice of HUD size, as an index into [`PaperSize::CHOICES`].
#[derive(Resource, Clone, Copy, PartialEq, Eq, Debug)]
pub struct PaperSize(pub usize);

impl PaperSize {
    pub const CHOICES: [(&str, f32); 4] = [("Smaller", 0.85), ("Normal", 1.0), ("Larger", 1.2), ("Largest", 1.45)];

    pub fn factor(self) -> f32 {
        Self::CHOICES.get(self.0).map_or(1.0, |c| c.1)
    }

    /// Keep the choice for the next run.
    pub fn store(self) {
        let _ = std::fs::create_dir_all(saves::dir());
        let _ = std::fs::write(path(), format!("paper_size={}\n", self.0));
    }
}

fn path() -> std::path::PathBuf {
    saves::dir().join("settings.txt")
}

fn read() -> usize {
    std::fs::read_to_string(path())
        .ok()
        .and_then(|s| s.lines().find_map(|l| l.strip_prefix("paper_size=").and_then(|v| v.trim().parse().ok())))
        .filter(|&i: &usize| i < PaperSize::CHOICES.len())
        .unwrap_or(1)
}

/// The scale for a window this many logical pixels high.
pub fn scale_for(height: f32, size: PaperSize) -> f32 {
    (height / 1080.0).max(0.8) * size.factor()
}

fn apply(windows: Query<&Window, With<PrimaryWindow>>, size: Res<PaperSize>, mut ui: ResMut<UiScale>) {
    let Ok(w) = windows.single() else { return };
    let s = scale_for(w.height(), *size);
    if (ui.0 - s).abs() > 0.001 {
        ui.0 = s;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_with_the_window() {
        let n = PaperSize(1);
        assert_eq!(scale_for(1080.0, n), 1.0);
        assert_eq!(scale_for(720.0, n), 0.8);
        assert!((scale_for(1440.0, n) - 1.333).abs() < 0.01);
        assert_eq!(scale_for(2160.0, n), 2.0);
        assert!(scale_for(1080.0, PaperSize(2)) > 1.0);
    }
}
