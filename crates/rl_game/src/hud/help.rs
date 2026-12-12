//! The tab that opens the handbook (F1), in the corner beside the survey
//! map. The book itself, keys and all, is `book`.

use super::{Action, HudFonts, card::Hoverable, theme::*};
use crate::AppState;
use bevy::prelude::*;

pub fn plugin(app: &mut App) {
    app.add_systems(OnEnter(AppState::Battle), setup);
}

fn setup(mut commands: Commands, fonts: Res<HudFonts>) {
    let f = &*fonts;
    commands.spawn((
        paper(Node { position_type: PositionType::Absolute, bottom: px(8), right: px(268), padding: UiRect::axes(px(10), px(4)), ..default() }),
        Action::Key(KeyCode::F1),
        Hoverable,
        super::Tip("The handbook: the arms, drill and manner of war in 1809, and the keys. Over anything with a note, F1 opens its page.".into()),
        Name::new("hud: handbook tab"),
        DespawnOnExit(AppState::Battle),
        children![label(&f.body, "F1  Handbook", 14.0, INK)],
    ));
}
