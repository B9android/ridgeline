//! One tooltip that follows the cursor: the [`Tip`] of the HUD element under
//! it (after a short pause), or, over the field, the unit or town there.
//!
//! When what is under the cursor has a handbook entry (a [`Lore`] up the
//! tree, or the unit's formation or arm, or a town), the tip adds the entry's
//! line in a softer ink and says F1 opens its page; [`HoveredLore`] tells the book.

use super::{HudFonts, HudPointer, Tip, roster::unit_tip, set_text, show, theme::*};
use crate::{
    AppState, GameSet, Origin,
    camera::cursor_ground,
    handbook::{self, HoveredLore, Lore},
    input::PLAYER,
    sim_bridge::SimRes,
};
use bevy::{
    picking::{hover::HoverMap, pointer::PointerId},
    prelude::*,
};
use rl_sim::{Morale, Sim};

pub fn plugin(app: &mut App) {
    app.add_systems(OnEnter(AppState::Battle), setup).add_systems(Update, update.in_set(GameSet::Present));
}

#[derive(Component)]
struct Tooltip;
#[derive(Component)]
struct TooltipText;
/// The handbook's line, in italic.
#[derive(Component)]
struct TooltipLore;
/// "F1: ..." beneath it.
#[derive(Component)]
struct TooltipHint;

/// Seconds the pointer rests on a HUD element before its tip shows.
const DELAY: f32 = 0.35;

fn setup(mut commands: Commands, fonts: Res<HudFonts>) {
    commands.spawn((
        paper(Node {
            position_type: PositionType::Absolute,
            max_width: px(360),
            padding: UiRect::axes(px(9), px(5)),
            display: Display::None,
            flex_direction: FlexDirection::Column,
            ..default()
        }),
        Tooltip,
        GlobalZIndex(1000),
        Pickable::IGNORE,
        children![
            (label(&fonts.body, "", 14.0, INK), TooltipText, Pickable::IGNORE),
            (
                Text::new(""),
                // Upright: an italic line is measured narrower than it is drawn and
                // would spill out of the paper.
                font(&fonts.body, 14.0),
                TextColor(INK_SOFT),
                Node { margin: UiRect::top(px(3)), ..default() },
                TooltipLore,
                Pickable::IGNORE,
                children![(TextSpan::new(""), font(&fonts.title, 11.0), TextColor(INK_SOFT), TooltipHint)],
            ),
        ],
    ));
}

/// What the field shows under the cursor: a unit (ours in full, the enemy
/// as it looks from here), or a town; and the handbook entry for it (foot by
/// formation, horse and guns by arm, towns).
fn field_tip(sim: &Sim, x: f32, y: f32) -> Option<(String, Option<&'static str>)> {
    let lore = |b: &rl_sim::Battalion| {
        Some(if b.morale == Morale::Routing {
            "morale"
        } else if b.kind == rl_sim::Arm::Infantry {
            handbook::formation_key(b.formation)
        } else {
            handbook::arm_key(b.kind)
        })
    };
    let p = Vec2::new(x, y);
    let unit = sim
        .bns
        .iter()
        .filter(|b| b.alive > 0)
        .map(|b| {
            let reach = (b.slots.line_frontage().to_num::<f32>() / 2.0).max(30.0);
            (b, Vec2::from(b.pos.to_f32()).distance(p), reach)
        })
        .filter(|&(_, d, reach)| d < reach)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(b, ..)| b);
    if let Some(b) = unit {
        if b.side == PLAYER {
            return Some((unit_tip(sim, b), lore(b)));
        }
        let men = (b.alive + 25) / 50 * 50;
        let state = if b.morale == Morale::Routing { ", running" } else { "" };
        return Some((format!("{}\nThe enemy: about {men} {} in {}{state}", b.name, arm_name(b.kind).to_lowercase(), b.formation.name()), lore(b)));
    }
    let c = sim.campaign.as_ref()?;
    let t = c.towns.iter().find(|t| Vec2::from(t.pos.to_f32()).distance(p) < 160.0)?;
    let kind = ["Town", "Village", "Hamlet"][t.rank.min(2) as usize];
    let holder = t.owner.map_or("nobody".to_string(), |s| format!("the {}", side_name(s)));
    let mut out = format!("{}\n{kind}, held by {holder}, garrison {}", t.name, t.garrison);
    let built: Vec<&str> = rl_sim::campaign::Building::ALL.iter().filter(|b| t.has(**b)).map(|b| b.name()).collect();
    if !built.is_empty() {
        out += &format!("\nBuilt: {}", built.join(", "));
    }
    if let Some((b, side, left)) = t.works {
        out += &format!("\nThe {} are building a {} ({left} h left)", side_name(side), b.name());
    }
    let mut key = "towns";
    if let Some((side, h)) = t.siege {
        out += &format!("\nBesieged by the {} for {h} h", side_name(side));
        key = "sieges";
    }
    Some((out, Some(key)))
}

#[allow(clippy::too_many_arguments)]
fn update(
    hover: Res<HoverMap>,
    tips: Query<&Tip>,
    lores: Query<&Lore>,
    parents: Query<&ChildOf>,
    hp: Res<HudPointer>,
    s: Res<SimRes>,
    origin: Res<Origin>,
    time: Res<Time>,
    windows: Query<&Window>,
    cams: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    mut tooltip: Query<(&mut Node, &ComputedNode), With<Tooltip>>,
    mut texts: Query<(&mut Text, &mut Node, Has<TooltipText>), (Without<Tooltip>, Or<(With<TooltipText>, With<TooltipLore>)>)>,
    mut hints: Query<&mut TextSpan, With<TooltipHint>>,
    mut hovered: ResMut<HoveredLore>,
    mut rest: Local<(Option<Entity>, f32)>,
) {
    let Ok((mut node, computed)) = tooltip.single_mut() else {
        return;
    };
    let Ok(win) = windows.single() else { return };
    let Some(cursor) = win.cursor_position() else {
        show(&mut node, false);
        hovered.0 = None;
        return;
    };
    // The nearest tip and handbook entry up the tree from anything under
    // the pointer (an element with only an entry shows the entry).
    let hud = hover.get(&PointerId::Mouse).and_then(|hits| {
        hits.keys().find_map(|&e| {
            let (mut tip, mut lore, mut owner) = (None, None, None);
            let mut at = Some(e);
            while let Some(x) = at {
                if tip.is_none()
                    && let Ok(t) = tips.get(x)
                    && !t.0.is_empty()
                {
                    tip = Some(t.0.clone());
                    owner = owner.or(Some(x));
                }
                if lore.is_none()
                    && let Ok(l) = lores.get(x)
                {
                    lore = Some(l.0);
                    owner = owner.or(Some(x));
                }
                if tip.is_some() && lore.is_some() {
                    break;
                }
                at = parents.get(x).ok().map(|p| p.parent());
            }
            let owner = owner?;
            let tip = tip.or_else(|| lore.and_then(handbook::entry).map(|e| e.title.to_string()))?;
            Some((owner, tip, lore))
        })
    });
    let now = time.elapsed_secs();
    let tip = if let Some((e, t, lore)) = hud {
        if rest.0 != Some(e) {
            *rest = (Some(e), now);
        }
        // F1 works at once; the tip waits for the pointer to rest.
        hovered.0 = lore;
        (now - rest.1 >= DELAY).then_some((t, lore))
    } else {
        rest.0 = None;
        if hp.over_ui || hp.targeting.is_some() {
            hovered.0 = None;
            None
        } else {
            let t = cursor_ground(&windows, &cams, &s.sim.world, &origin).and_then(|(x, y)| field_tip(&s.sim, x, y));
            hovered.0 = t.as_ref().and_then(|t| t.1);
            t
        }
    };
    show(&mut node, tip.is_some());
    let Some((tip, lore)) = tip else { return };
    let entry = lore.and_then(handbook::entry);
    // The entry's line, unless the tip already says it.
    let line = entry.map_or("", |e| e.tip);
    let line = if tip.contains(line) { "" } else { line };
    let hint = entry.map_or(String::new(), |e| format!("{}F1: the handbook, \u{201c}{}\u{201d}", if line.is_empty() { "" } else { "\n" }, e.title));
    // A fixed measure when the handbook adds its lines: wrapped text in a
    // box that sizes to its content was measured a line short.
    let want = if entry.is_some() { px(360) } else { Val::Auto };
    if node.width != want {
        node.width = want;
    }
    for mut h in &mut hints {
        if h.0 != hint {
            h.0.clone_from(&hint);
        }
    }
    for (mut t, mut n, main) in &mut texts {
        let v = if main { tip.as_str() } else { line };
        set_text(&mut t, v);
        show(&mut n, main || entry.is_some());
    }
    // Beside the cursor, flipped to stay on screen.
    let size = computed.size() * computed.inverse_scale_factor();
    let (w, h) = (win.width(), win.height());
    let x = if cursor.x + 18.0 + size.x > w { cursor.x - 12.0 - size.x } else { cursor.x + 18.0 };
    let y = if cursor.y + 20.0 + size.y > h { cursor.y - 8.0 - size.y } else { cursor.y + 20.0 };
    node.left = px(x.max(0.0));
    node.top = px(y.max(0.0));
}
