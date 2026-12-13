//! First-time hints: a short note pinned below the order of battle the
//! first time something happens (the first minute on the field, the first
//! unit chosen, the first courier, the enemy first seen, the first fire, the
//! first campaign). Each is shown once, ever: the ones read are kept in
//! `hints.txt` beside the saves. "Got it" puts a note away; "No more hints"
//! puts them all away for good. Each note carries its handbook article
//! (rest on it, or right-click it).
//!
//! Screenshots (`--screenshot`) show no hints, unless `--hint <id>` asks for
//! one.

use super::{HudFonts, Lore, card::Hoverable, screens::Screen, set_text, show, theme::*};
use crate::{
    AppState, GameSet, Launch,
    command_ui::Selection,
    input::PLAYER,
    sim_bridge::SimRes,
    ui_motion::Appear,
};
use bevy::{picking::events::PointerClick, prelude::*};
use rl_sim::Sim;
use std::collections::BTreeSet;

pub fn plugin(app: &mut App) {
    app.insert_resource(Hints::load())
        .add_systems(OnEnter(AppState::Battle), setup)
        .add_systems(Update, pick.in_set(GameSet::Present))
        .add_observer(on_click);
}

/// One hint: its id (as kept in the file), when it is due, what it says,
/// and its handbook article.
pub struct Hint {
    pub id: &'static str,
    due: fn(&Due) -> bool,
    pub text: &'static str,
    pub lore: &'static str,
}

/// What a hint can be due on.
pub struct Due<'a> {
    pub sim: &'a Sim,
    /// Seconds on the field, by the wall clock.
    pub on_field_s: f32,
    pub chosen: bool,
}

impl Due<'_> {
    fn courier(&self) -> bool {
        self.sim.couriers.iter().any(|c| c.side == PLAYER)
    }
    fn enemy_seen(&self) -> bool {
        !self.sim.belief[PLAYER.idx()].is_empty()
    }
    fn under_fire(&self) -> bool {
        self.sim.bns.iter().any(|b| b.side == PLAYER && b.last_fire_in > 0)
    }
}

/// In the order they are best met.
pub const HINTS: &[Hint] = &[
    Hint {
        id: "campaign",
        due: |d| d.sim.campaign.is_some() && d.on_field_s > 2.0,
        text: "On campaign, C opens the map of the country and N the army. Regiments far from a town, a depot or the train go hungry: the Supply staff map shows where they are fed.",
        lore: "supply",
    },
    Hint {
        id: "start",
        due: |d| d.on_field_s > 2.0,
        text: "Your regiments are listed in the order of battle, above. Click one there or on the field to command it alone; with none chosen, orders go to the whole army.",
        lore: "command",
    },
    Hint {
        id: "march",
        due: |d| d.chosen,
        text: "Right-click the ground to march there. Every other order is a button on the card at the foot of the screen; rest on one to learn what it does.",
        lore: "march",
    },
    Hint {
        id: "courier",
        due: |d| d.courier(),
        text: "A unit far from the general gets its orders by courier. The rider is on the field, and nothing happens until he arrives: the Command staff map shows how long the ride is.",
        lore: "courier",
    },
    Hint {
        id: "enemy",
        due: |d| d.enemy_seen(),
        text: "The enemy is reported. You see him yourself only where your general can, or close to your own men; elsewhere red rings mark where he was last reported, not where he is now.",
        lore: "belief",
    },
    Hint {
        id: "general",
        due: |d| d.on_field_s > 90.0,
        text: "The gilt ring is your general's presence: men inside it take fire better and rally sooner. Z sends him where he is needed, X brings him back. Near the enemy he can be hit.",
        lore: "general",
    },
    Hint {
        id: "fire",
        due: |d| d.under_fire(),
        text: "Under fire. A unit's order and resolve fall as it is hit, and a broken one runs. Right-click anything on your papers to read about it in the handbook.",
        lore: "cohesion",
    },
];

/// Seconds between one hint and the next, so they never crowd the player.
const GAP_S: f32 = 10.0;
/// A hint not put away goes by itself after this long.
const LIFE_S: f32 = 40.0;

#[derive(Resource)]
pub struct Hints {
    /// The ids already read.
    seen: BTreeSet<String>,
    /// No more hints, ever.
    off: bool,
    /// The hint showing, and since when.
    showing: Option<(usize, f32)>,
    /// When the last hint went away.
    last: f32,
    /// When this field opened.
    opened: f32,
}

impl Hints {
    fn path() -> std::path::PathBuf {
        crate::saves::dir().join("hints.txt")
    }

    fn load() -> Hints {
        let text = std::fs::read_to_string(Self::path()).unwrap_or_default();
        Hints::from_text(&text)
    }

    fn from_text(text: &str) -> Hints {
        let mut seen = BTreeSet::new();
        let mut off = false;
        for l in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
            if l == "off" {
                off = true;
            } else {
                seen.insert(l.to_string());
            }
        }
        Hints { seen, off, showing: None, last: f32::NEG_INFINITY, opened: 0.0 }
    }

    fn to_text(&self) -> String {
        let mut s: String = self.seen.iter().map(|id| format!("{id}\n")).collect();
        if self.off {
            s += "off\n";
        }
        s
    }

    fn store(&self) {
        let p = Self::path();
        if let Some(d) = p.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = std::fs::write(p, self.to_text());
    }

    /// The next hint due, if any, that has not been read.
    pub fn next(&self, due: &Due) -> Option<usize> {
        if self.off {
            return None;
        }
        HINTS.iter().position(|h| !self.seen.contains(h.id) && (h.due)(due))
    }

    fn put_away(&mut self, now: f32) {
        if let Some((i, _)) = self.showing.take() {
            self.seen.insert(HINTS[i].id.to_string());
            self.last = now;
            self.store();
        }
    }
}

#[derive(Component)]
struct Note;
#[derive(Component)]
struct NoteText;
#[derive(Component, Clone, Copy)]
enum Act {
    GotIt,
    NoMore,
}

fn setup(mut commands: Commands, fonts: Res<HudFonts>, time: Res<Time>, mut hints: ResMut<Hints>) {
    hints.opened = time.elapsed_secs();
    hints.showing = None;
    let f = &*fonts;
    commands
        .spawn((
            paper(Node {
                position_type: PositionType::Absolute,
                left: px(8),
                top: px(392),
                width: px(330),
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(px(10)),
                row_gap: px(6),
                display: Display::None,
                ..default()
            }),
            Note,
            Lore("command"),
            Hoverable,
            Appear::slide(Vec2::new(-24.0, 0.0), 0.35),
            Name::new("hud: hint"),
        ))
        .insert(BorderColor::all(GILT))
        .with_children(|n| {
            n.spawn((label(&f.title, "A word to the new officer", 14.0, INK_SOFT), Pickable::IGNORE));
            n.spawn((label(&f.body, "", 15.0, INK), NoteText, Pickable::IGNORE));
            n.spawn(Node { flex_direction: FlexDirection::Row, justify_content: JustifyContent::SpaceBetween, ..default() }).with_children(|r| {
                for (words, act) in [("Got it", Act::GotIt), ("No more hints", Act::NoMore)] {
                    r.spawn((
                        Node { padding: UiRect::axes(px(10), px(2)), border: UiRect::all(px(1)), border_radius: BorderRadius::all(px(3)), ..default() },
                        BackgroundColor(PAPER_HI),
                        BorderColor::all(RULE),
                        act,
                        Hoverable,
                        children![(label(&f.body, words, 13.0, INK), Pickable::IGNORE)],
                    ));
                }
            });
        });
}

#[allow(clippy::too_many_arguments)]
fn pick(
    s: Res<SimRes>,
    sel: Res<Selection>,
    screen: Res<Screen>,
    launch: Res<Launch>,
    time: Res<Time>,
    mut hints: ResMut<Hints>,
    mut note: Query<(&mut Node, &mut Lore, &mut Appear), With<Note>>,
    mut text: Query<&mut Text, With<NoteText>>,
) {
    let Ok((mut node, mut lore, mut appear)) = note.single_mut() else { return };
    let now = time.elapsed_secs();
    let forced = launch.hint.as_deref().and_then(|id| HINTS.iter().position(|h| h.id == id));
    if launch.screenshot.is_some() && forced.is_none() {
        show(&mut node, false);
        return;
    }
    if let Some((_, since)) = hints.showing
        && now - since > LIFE_S
        && forced.is_none()
    {
        hints.put_away(now);
    }
    if hints.showing.is_none() && *screen == Screen::None && now - hints.last > GAP_S {
        let due = Due { sim: &s.sim, on_field_s: now - hints.opened, chosen: !sel.units.is_empty() };
        let next = forced.or_else(|| hints.next(&due));
        if let Some(i) = next {
            hints.showing = Some((i, now));
            if let Ok(mut t) = text.single_mut() {
                set_text(&mut t, HINTS[i].text);
            }
            lore.0 = HINTS[i].lore;
            appear.replay();
        }
    }
    show(&mut node, hints.showing.is_some() && *screen == Screen::None);
}

fn on_click(mut click: On<PointerClick>, acts: Query<&Act>, time: Res<Time>, mut hints: ResMut<Hints>) {
    let Ok(&act) = acts.get(click.entity) else { return };
    click.propagate(false);
    let now = time.elapsed_secs();
    if let Act::NoMore = act {
        hints.off = true;
    }
    hints.put_away(now);
    hints.store();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hints_are_kept_and_have_handbook_pages() {
        let mut ids = BTreeSet::new();
        for h in HINTS {
            assert!(ids.insert(h.id), "{} is unique", h.id);
            assert!(crate::lore::entry(h.lore).is_some(), "{} has a handbook page", h.lore);
            assert!(h.text.len() < 240, "{} is short", h.id);
        }
        let mut h = Hints::from_text("start\nmarch\n");
        assert!(h.seen.contains("march") && !h.off);
        h.off = true;
        let again = Hints::from_text(&h.to_text());
        assert!(again.off && again.seen.len() == 2);
    }

    #[test]
    fn each_hint_comes_once_in_order() {
        let world = std::sync::Arc::new(rl_world::World::generate(rl_world::WorldParams { seed: 1809, size_m: 6_144, spacing_m: 32 }));
        let sim = rl_sim::scenario::battle(world, false);
        let mut h = Hints::from_text("");
        let early = Due { sim: &sim, on_field_s: 0.5, chosen: false };
        assert_eq!(h.next(&early), None, "not in the first moment");
        let due = Due { sim: &sim, on_field_s: 5.0, chosen: true };
        let first = h.next(&due).unwrap();
        assert_eq!(HINTS[first].id, "start", "a battle is not a campaign");
        h.showing = Some((first, 0.0));
        h.seen.insert(HINTS[first].id.into());
        h.showing = None;
        assert_eq!(h.next(&due).map(|i| HINTS[i].id), Some("march"));
        h.off = true;
        assert_eq!(h.next(&due), None);
    }
}
