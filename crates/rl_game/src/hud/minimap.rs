//! The survey: the whole island as an engraved map, with our units, the
//! enemy as reported to headquarters, towns, works and the camera's view.
//! Click or drag on it to look there.
//!
//! The ground is drawn once, as an engraved paper map (`papermap`);
//! the marks are painted over a copy a few times a second.

use super::{HudFonts, HudPointer, Tip, theme::*};
use crate::{
    AppState, GameSet, Origin,
    camera::{CamRig, ground_hit},
    command_ui::Selection,
    from3,
    input::PLAYER,
    sim_bridge::SimRes,
};
use bevy::{
    asset::RenderAssetUsages,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
    ui::UiGlobalTransform,
};

pub fn plugin(app: &mut App) {
    app.add_systems(OnEnter(AppState::Battle), setup).add_systems(Update, (click, paint).chain().in_set(GameSet::Present));
}

/// Map pixels per side.
const N: usize = 256;
/// On-screen size.
const SIZE: f32 = 232.0;

#[derive(Resource)]
struct Survey {
    base: Vec<u8>,
    image: Handle<Image>,
    next: f32,
}

#[derive(Component)]
struct MapImage;

fn setup(mut commands: Commands, fonts: Res<HudFonts>, s: Res<SimRes>, mut images: ResMut<Assets<Image>>) {
    // ui: the survey is drawn in the same engraved style as the campaign map.
    let base = super::papermap::draw(&s.sim.world, super::papermap::Style { n: N, frame: false });
    let mut image = Image::new_fill(
        Extent3d { width: N as u32, height: N as u32, depth_or_array_layers: 1 },
        TextureDimension::D2,
        &[0, 0, 0, 255],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    image.data = Some(base.clone());
    let handle = images.add(image);
    commands.insert_resource(Survey { base, image: handle.clone(), next: 0.0 });
    let f = &*fonts;
    // The staff maps sit on top of the survey, in one column at the corner.
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                bottom: px(8),
                right: px(8),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::FlexEnd,
                row_gap: px(6),
                ..default()
            },
            Pickable::IGNORE,
            Name::new("hud: survey corner"),
        ))
        .with_children(|col| {
            super::overlay_bar::spawn(col, f, SIZE + 19.0);
            col.spawn((paper(Node { flex_direction: FlexDirection::Column, padding: UiRect::all(px(7)), ..default() }), Name::new("hud: survey map")))
        .with_children(|p| {
            p.spawn(Node { flex_direction: FlexDirection::Row, justify_content: JustifyContent::SpaceBetween, align_items: AlignItems::Baseline, ..default() })
                .with_children(|r| {
                    r.spawn(label(&f.title, "Survey of the Field", 15.0, INK));
                    r.spawn(label(&f.body, "N ↑", 12.0, INK_SOFT));
                });
            p.spawn((
                ImageNode::new(handle),
                Node { width: px(SIZE), height: px(SIZE), margin: UiRect::top(px(3)), border: UiRect::all(px(1)), ..default() },
                BorderColor::all(RULE),
                MapImage,
                super::Lore("belief"),
                Tip("Click or drag to look there.\nBlue: our units (gold, selected). Red: the enemy as last reported.\nSquares: towns. Gilt: what the camera sees.".into()),
            ));
        });
        });
}

/// Click or drag on the map: look there. A click flies the camera over; a
/// drag that began on the map carries it along.
fn click(
    mouse: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window>,
    map: Query<(&ComputedNode, &UiGlobalTransform), With<MapImage>>,
    s: Res<SimRes>,
    mut rig: ResMut<CamRig>,
    mut hp: ResMut<HudPointer>,
    mut dragging: Local<bool>,
) {
    if !mouse.pressed(MouseButton::Left) {
        *dragging = false;
        return;
    }
    let (Ok(win), Ok((node, gt))) = (windows.single(), map.single()) else {
        return;
    };
    let Some(cursor) = win.cursor_position() else {
        return;
    };
    let size = node.size();
    let rel = (cursor * win.scale_factor() - (gt.translation - size / 2.0)) / size;
    let inside = (0.0..=1.0).contains(&rel.x) && (0.0..=1.0).contains(&rel.y);
    let world = s.sim.world.size_m() as f32;
    let to = Vec2::new(rel.x.clamp(0.0, 1.0) * world, (1.0 - rel.y.clamp(0.0, 1.0)) * world);
    if mouse.just_pressed(MouseButton::Left) {
        if inside {
            *dragging = true;
            hp.fly_to = Some(to);
        }
    } else if *dragging && hp.fly_to.is_none_or(|f| f.distance(to) > 1.0) {
        rig.focus = to;
        hp.fly_to = None;
    }
}

fn put(buf: &mut [u8], x: i32, y: i32, c: [u8; 3]) {
    if x < 0 || y < 0 || x >= N as i32 || y >= N as i32 {
        return;
    }
    let k = (y as usize * N + x as usize) * 4;
    buf[k..k + 3].copy_from_slice(&c);
}

fn square(buf: &mut [u8], x: i32, y: i32, r: i32, c: [u8; 3]) {
    for dy in -r..=r {
        for dx in -r..=r {
            put(buf, x + dx, y + dy, c);
        }
    }
}

fn ring(buf: &mut [u8], x: i32, y: i32, r: i32, c: [u8; 3]) {
    for d in -r..=r {
        put(buf, x + d, y - r, c);
        put(buf, x + d, y + r, c);
        put(buf, x - r, y + d, c);
        put(buf, x + r, y + d, c);
    }
}

fn line(buf: &mut [u8], a: Vec2, b: Vec2, c: [u8; 3]) {
    let steps = (b - a).abs().max_element().ceil().clamp(1.0, 2.0 * N as f32) as i32;
    for k in 0..=steps {
        let p = a.lerp(b, k as f32 / steps as f32);
        put(buf, p.x.round() as i32, p.y.round() as i32, c);
    }
}

fn c8(c: Color) -> [u8; 3] {
    let s = c.to_srgba();
    [(s.red * 255.0) as u8, (s.green * 255.0) as u8, (s.blue * 255.0) as u8]
}

/// Paint the marks over the ground a few times a second.
fn paint(
    time: Res<Time>,
    s: Res<SimRes>,
    sel: Res<Selection>,
    origin: Res<Origin>,
    cams: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    rig: Res<CamRig>,
    mut survey: ResMut<Survey>,
    mut images: ResMut<Assets<Image>>,
) {
    let now = time.elapsed_secs();
    if now < survey.next {
        return;
    }
    survey.next = now + 0.15;
    let sim = &s.sim;
    let size = sim.world.size_m() as f32;
    let to_px = |x: f32, y: f32| Vec2::new(x / size * N as f32, (1.0 - y / size) * N as f32);
    let ipx = |x: f32, y: f32| {
        let p = to_px(x, y);
        (p.x as i32, p.y as i32)
    };
    let mut buf = survey.base.clone();
    // Towns, by holder on campaign.
    if let Some(c) = &sim.campaign {
        for t in &c.towns {
            let (x, y) = ipx(t.pos.to_f32().0, t.pos.to_f32().1);
            let fill = t.owner.map_or([150, 140, 120], |s| c8(side_color(s)));
            let r = if t.rank == 0 { 3 } else { 2 };
            square(&mut buf, x, y, r, fill);
            ring(&mut buf, x, y, r + 1, [40, 30, 20]);
        }
    } else {
        for t in &sim.world.settlements {
            let (x, y) = ipx(t.pos.to_f32().0, t.pos.to_f32().1);
            square(&mut buf, x, y, 1, [95, 60, 45]);
        }
    }
    for w in &sim.works {
        let (x, y) = ipx(w.pos.to_f32().0, w.pos.to_f32().1);
        square(&mut buf, x, y, 1, [90, 70, 45]);
    }
    // The enemy as reported to our headquarters.
    let red = c8(ALLIED);
    for c in &sim.belief[PLAYER.idx()] {
        let (x, y) = ipx(c.pos.to_f32().0, c.pos.to_f32().1);
        if c.routing {
            ring(&mut buf, x, y, 1, red);
        } else {
            square(&mut buf, x, y, 1, red);
            ring(&mut buf, x, y, 2, [60, 20, 15]);
        }
    }
    // Ours.
    let blue = c8(FRENCH);
    for b in sim.bns.iter().filter(|b| b.side == PLAYER && b.alive > 0) {
        let (x, y) = ipx(b.pos.to_f32().0, b.pos.to_f32().1);
        if sel.units.contains(&b.id) {
            square(&mut buf, x, y, 3, c8(GILT));
        }
        square(&mut buf, x, y, 2, blue);
    }
    // What the camera sees: the ground under the screen's corners.
    if let Ok((cam, gt)) = cams.single()
        && let Some(vp) = cam.logical_viewport_size()
    {
        let corners = [Vec2::new(0.0, 0.0), Vec2::new(vp.x, 0.0), Vec2::new(vp.x, vp.y), Vec2::new(0.0, vp.y)];
        let pts: Vec<Vec2> = corners
            .iter()
            .filter_map(|&c| {
                let ray = cam.viewport_to_world(gt, c).ok()?;
                let (x, y) = ground_hit(&sim.world, &origin, ray).unwrap_or_else(|| from3(&origin, ray.origin + *ray.direction * rig.dist * 4.0));
                Some(to_px(x, y))
            })
            .collect();
        if pts.len() == 4 {
            for k in 0..4 {
                line(&mut buf, pts[k], pts[(k + 1) % 4], c8(GILT));
            }
        }
        let f = to_px(rig.focus.x, rig.focus.y);
        line(&mut buf, f - Vec2::X * 2.0, f + Vec2::X * 2.0, [40, 30, 20]);
        line(&mut buf, f - Vec2::Y * 2.0, f + Vec2::Y * 2.0, [40, 30, 20]);
    }
    if let Some(mut img) = images.get_mut(&survey.image) {
        img.data = Some(buf);
    }
}
