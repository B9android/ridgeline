//! Full-screen sheets laid over the field: the book of orders (Esc: save,
//! load, leave), the army (N) and the campaign map (C). One is open at a
//! time. While one is open the clock stops, and it starts again as it was
//! when the sheet closes.
//!
//! Esc closes what is open, nearest first: a waiting order or a blueprint,
//! a menu or the keys card, a sheet; with nothing open it opens the book of
//! orders.
//!
//! Also here: the names the player gives regiments. They are the player's
//! own and never reach the sim; they are saved beside the game.

use super::HudPointer;
use crate::{AppState, Launch, command_ui::Menu, sim_bridge::SimRes, works::Blueprint};
use bevy::{picking::PickingSystems, prelude::*};
use rl_sim::Battalion;
use std::collections::BTreeMap;

pub fn plugin(app: &mut App) {
    app.init_resource::<Screen>()
        .init_resource::<HelpOpen>()
        .init_resource::<Names>()
        .init_resource::<Typing>()
        .add_systems(OnEnter(AppState::Battle), (load_names, open_sheet))
        .add_systems(
            PreUpdate,
            keys.after(PickingSystems::Last)
                .before(super::pointer)
                .run_if(in_state(AppState::Battle)),
        )
        .add_systems(Update, hold_clock.run_if(in_state(AppState::Battle)));
}

/// Which sheet covers the field.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Screen {
    #[default]
    None,
    /// The book of orders: save, load, leave.
    Pause,
    /// The army: every regiment, its name, raising new ones.
    Army,
    /// The campaign map.
    Map,
    /// The handbook (F1, or a right-click on anything with an article).
    Handbook,
}

/// The keys card (F1) is open.
#[derive(Resource, Default)]
pub struct HelpOpen(pub bool);

/// Names the player gave regiments, by battalion id.
#[derive(Resource, Default, Clone, Debug)]
pub struct Names(pub BTreeMap<u32, String>);

impl Names {
    /// The regiment's name as the player sees it.
    pub fn of<'a>(&'a self, b: &'a Battalion) -> &'a str {
        self.0.get(&b.id).map_or(b.name.as_str(), String::as_str)
    }
    pub fn list(&self) -> Vec<(u32, String)> {
        self.0.iter().map(|(k, v)| (*k, v.clone())).collect()
    }
}

/// M10: `--sheet army|map` opens a sheet at the start.
fn open_sheet(launch: Res<Launch>, mut screen: ResMut<Screen>, mut book: ResMut<super::help::Book>) {
    match launch.sheet.as_deref() {
        Some("army") => *screen = Screen::Army,
        Some("map") => *screen = Screen::Map,
        Some(h) if h.starts_with("handbook") => {
            *screen = Screen::Handbook;
            if let Some(key) = h.strip_prefix("handbook:") {
                book.at_entry(key);
            }
        }
        _ => {}
    }
}

fn load_names(launch: Res<Launch>, mut names: ResMut<Names>) {
    if let Some(path) = &launch.load {
        names.0 = crate::saves::read_names(std::path::Path::new(path))
            .into_iter()
            .collect();
    }
}

/// Esc, C and N.
pub fn keys(
    keys: Res<ButtonInput<KeyCode>>,
    hp: Res<HudPointer>,
    menu: Res<Menu>,
    bp: Res<Blueprint>,
    help: Res<HelpOpen>,
    s: Res<SimRes>,
    mut screen: ResMut<Screen>,
    typing: Res<Typing>,
    mut settings: ResMut<super::settings::SettingsOpen>,
) {
    if typing.0.is_some() {
        return;
    }
    if keys.just_pressed(KeyCode::Escape) && settings.0 {
        settings.0 = false;
        return;
    }
    if keys.just_pressed(KeyCode::Escape) {
        let busy = hp.targeting.is_some() || *menu != Menu::None || bp.kind.is_some() || help.0;
        if *screen != Screen::None {
            *screen = Screen::None;
        } else if !busy {
            *screen = Screen::Pause;
        }
        return;
    }
    if *screen == Screen::Pause {
        return;
    }
    for (k, want) in [(KeyCode::KeyN, Screen::Army), (KeyCode::KeyC, Screen::Map)] {
        if keys.just_pressed(k) {
            if want == Screen::Map && s.sim.campaign.is_none() {
                // The survey in the corner is the map of a single battle.
                continue;
            }
            *screen = if *screen == want { Screen::None } else { want };
        }
    }
}

/// A text field taking keystrokes (a regiment being renamed): keys go to it
/// and not to the game.
#[derive(Resource, Default)]
pub struct Typing(pub Option<u32>);

/// Stop the clock while a sheet is open; on closing, put it back as it was.
fn hold_clock(screen: Res<Screen>, mut s: ResMut<SimRes>, mut was: Local<Option<bool>>) {
    let open = *screen != Screen::None;
    match (open, *was) {
        (true, None) => {
            *was = Some(s.paused);
            s.paused = true;
        }
        (false, Some(p)) => {
            s.paused = p;
            *was = None;
        }
        _ => {}
    }
}

/// Spawn a sheet's root when its screen opens and despawn it when it
/// closes. Returns true on the frame it should be built.
pub fn sync_root<T: Component>(
    commands: &mut Commands,
    screen: &Screen,
    want: Screen,
    roots: &Query<Entity, With<T>>,
) -> bool {
    let open = *screen == want;
    let have = !roots.is_empty();
    if !open && have {
        for e in roots {
            commands.entity(e).despawn();
        }
    }
    open && !have
}
