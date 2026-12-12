//! One tooltip that follows the cursor: the [`Tip`] of the HUD element under
//! it (after a short pause), or, over the field, the unit or town there.

use super::{HudFonts, HudPointer, Tip, roster::unit_tip, set_text, show, theme::*};
use crate::{AppState, GameSet, Origin, camera::cursor_ground, input::PLAYER, sim_bridge::SimRes};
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

/// Seconds the pointer rests on a HUD element before its tip shows.
const DELAY: f32 = 0.35;

fn setup(mut commands: Commands, fonts: Res<HudFonts>) {
    commands.spawn((
        paper(Node {
            position_type: PositionType::Absolute,
            max_width: px(360),
            padding: UiRect::axes(px(9), px(5)),
            display: Display::None,
            ..default()
        }),
        Tooltip,
        GlobalZIndex(1000),
        Pickable::IGNORE,
        children![(label(&fonts.body, "", 14.0, INK), TooltipText, Pickable::IGNORE)],
    ));
}

/// What the field shows under the cursor: a unit (ours in full, the enemy
/// as it looks from here), or a town.
fn field_tip(sim: &Sim, x: f32, y: f32) -> Option<String> {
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
            return Some(unit_tip(sim, b));
        }
        let men = (b.alive + 25) / 50 * 50;
        let state = if b.morale == Morale::Routing { ", running" } else { "" };
        return Some(format!("{}\nThe enemy: about {men} {} in {}{state}", b.name, arm_name(b.kind).to_lowercase(), b.formation.name()));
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
    if let Some((side, h)) = t.siege {
        out += &format!("\nBesieged by the {} for {h} h", side_name(side));
    }
    Some(out)
}

fn update(
    hover: Res<HoverMap>,
    tips: Query<&Tip>,
    parents: Query<&ChildOf>,
    hp: Res<HudPointer>,
    s: Res<SimRes>,
    origin: Res<Origin>,
    time: Res<Time>,
    windows: Query<&Window>,
    cams: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    mut tooltip: Query<(&mut Node, &ComputedNode), With<Tooltip>>,
    mut text: Query<&mut Text, With<TooltipText>>,
    mut rest: Local<(Option<Entity>, f32)>,
    ui: Res<UiScale>,
) {
    let Ok((mut node, computed)) = tooltip.single_mut() else {
        return;
    };
    let Ok(win) = windows.single() else { return };
    let Some(cursor) = win.cursor_position() else {
        show(&mut node, false);
        return;
    };
    // The nearest tip up the tree from anything under the pointer.
    let hud = hover.get(&PointerId::Mouse).and_then(|hits| {
        hits.keys().find_map(|&e| {
            let mut at = Some(e);
            while let Some(x) = at {
                if let Ok(t) = tips.get(x)
                    && !t.0.is_empty()
                {
                    return Some((x, t.0.clone()));
                }
                at = parents.get(x).ok().map(|p| p.parent());
            }
            None
        })
    });
    let now = time.elapsed_secs();
    let tip = if let Some((e, t)) = hud {
        if rest.0 != Some(e) {
            *rest = (Some(e), now);
        }
        (now - rest.1 >= DELAY).then_some(t)
    } else {
        rest.0 = None;
        if hp.over_ui || hp.targeting.is_some() {
            None
        } else {
            cursor_ground(&windows, &cams, &s.sim.world, &origin).and_then(|(x, y)| field_tip(&s.sim, x, y))
        }
    };
    show(&mut node, tip.is_some());
    let Some(tip) = tip else { return };
    if let Ok(mut t) = text.single_mut() {
        set_text(&mut t, &tip);
    }
    // Beside the cursor, flipped to stay on screen.
    // ui: in interface units (the papers are scaled to the window).
    let size = computed.size() * computed.inverse_scale_factor();
    let k = ui.0.max(0.1);
    let cursor = cursor / k;
    let (w, h) = (win.width() / k, win.height() / k);
    let x = if cursor.x + 18.0 + size.x > w { cursor.x - 12.0 - size.x } else { cursor.x + 18.0 };
    let y = if cursor.y + 20.0 + size.y > h { cursor.y - 8.0 - size.y } else { cursor.y + 20.0 };
    node.left = px(x.max(0.0));
    node.top = px(y.max(0.0));
}
