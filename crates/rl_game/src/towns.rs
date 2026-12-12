//! Campaign towns on the map: a banner in the holder's colours (French blue,
//! Allied red, white while nobody holds it), and a marker for each building:
//! depot (brown), barracks (grey), academy (white); a building going up shows
//! as a low frame. Banners grow with the camera distance so the war's map
//! stays readable from high up.
//!
//! A town under siege shows a bar under its banner in the besiegers'
//! colours, filling as the hours of the siege run (`territory::TownState`).

use crate::{AppState, GameSet, Origin, camera::CamRig, sim_bridge::SimRes, to3};
use bevy::prelude::*;
use rl_sim::Side;
use rl_sim::campaign::Building;
use rl_sim::territory::TownState;

pub struct TownsPlugin;

impl Plugin for TownsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(AppState::Battle), setup)
            .add_systems(Update, sync_towns.in_set(GameSet::Present).after(crate::camera::camera_control));
    }
}

#[derive(Component)]
struct Banner(usize);

#[derive(Component)]
struct Pole(usize);

#[derive(Component)]
struct BuildingMark(usize, Building);

/// The siege bar under the banner: as long as the siege is done.
#[derive(Component)]
struct SiegeBar(usize);

/// A flat diamond on the ground in the holder's colours: what reads from
/// straight above.
#[derive(Component)]
struct Plate(usize);

#[derive(Resource)]
struct Colours {
    owner: [Handle<StandardMaterial>; 3],
}

fn setup(mut commands: Commands, s: Res<SimRes>, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    let Some(c) = &s.sim.campaign else { return };
    let mut paint = |r: f32, g: f32, b: f32| materials.add(StandardMaterial { base_color: Color::srgb(r, g, b), perceptual_roughness: 0.7, ..default() });
    let owner = [paint(0.16, 0.28, 0.70), paint(0.72, 0.12, 0.12), paint(0.92, 0.90, 0.84)];
    let wood = paint(0.30, 0.22, 0.14);
    let marks = [paint(0.45, 0.30, 0.16), paint(0.50, 0.50, 0.52), paint(0.95, 0.95, 0.92)];
    let cube = meshes.add(Cuboid::new(1.0, 1.0, 1.0));
    for (i, _) in c.towns.iter().enumerate() {
        commands.spawn((Pole(i), Mesh3d(cube.clone()), MeshMaterial3d(wood.clone()), Transform::default()));
        commands.spawn((Banner(i), Mesh3d(cube.clone()), MeshMaterial3d(owner[2].clone()), Transform::default()));
        commands.spawn((Plate(i), Mesh3d(cube.clone()), MeshMaterial3d(owner[2].clone()), Transform::default(), Visibility::default()));
        commands.spawn((SiegeBar(i), Mesh3d(cube.clone()), MeshMaterial3d(owner[2].clone()), Transform::default(), Visibility::Hidden));
        for b in Building::ALL {
            commands.spawn((BuildingMark(i, b), Mesh3d(cube.clone()), MeshMaterial3d(marks[b as usize].clone()), Transform::default(), Visibility::Hidden));
        }
    }
    commands.insert_resource(Colours { owner });
}

fn sync_towns(
    s: Res<SimRes>,
    origin: Res<Origin>,
    rig: Res<CamRig>,
    colours: Option<Res<Colours>>,
    mut banners: Query<(&Banner, &mut Transform, &mut MeshMaterial3d<StandardMaterial>), (Without<Pole>, Without<BuildingMark>, Without<Plate>, Without<SiegeBar>)>,
    mut poles: Query<(&Pole, &mut Transform), (Without<Banner>, Without<BuildingMark>, Without<Plate>, Without<SiegeBar>)>,
    mut marks: Query<(&BuildingMark, &mut Transform, &mut Visibility), (Without<Banner>, Without<Pole>, Without<Plate>, Without<SiegeBar>)>,
    mut plates: Query<(&Plate, &mut Transform, &mut MeshMaterial3d<StandardMaterial>, &mut Visibility), (Without<Banner>, Without<Pole>, Without<BuildingMark>, Without<SiegeBar>)>,
    mut bars: Query<
        (&SiegeBar, &mut Transform, &mut MeshMaterial3d<StandardMaterial>, &mut Visibility),
        (Without<Banner>, Without<Pole>, Without<BuildingMark>, Without<Plate>),
    >,
) {
    let (Some(c), Some(colours)) = (&s.sim.campaign, colours) else { return };
    let w = &s.sim.world;
    let grow = (rig.dist / 400.0).max(1.0);
    let base = |i: usize| {
        let (x, y) = c.towns[i].pos.to_f32();
        (x, y, w.height_f32(x, y).max(0.0))
    };
    for (p, mut tr) in &mut poles {
        let (x, y, h) = base(p.0);
        let tall = 16.0 * grow;
        tr.set_if_neq(Transform { translation: to3(&origin, x, y, h + tall / 2.0), scale: Vec3::new(0.5 * grow, tall, 0.5 * grow), ..default() });
    }
    for (b, mut tr, mut mat) in &mut banners {
        let (x, y, h) = base(b.0);
        let want = &colours.owner[match c.towns[b.0].owner {
            Some(Side::French) => 0,
            Some(Side::Allied) => 1,
            None => 2,
        }];
        if mat.0 != *want {
            mat.0 = want.clone();
        }
        let (fw, fh) = (9.0 * grow, 6.0 * grow);
        tr.set_if_neq(Transform {
            translation: to3(&origin, x + fw / 2.0, y, h + 16.0 * grow - fh / 2.0),
            scale: Vec3::new(fw, fh, 0.4 * grow),
            ..default()
        });
    }
    // The diamond is for reading from high up; close to, it would float
    // across the streets at knee height (M14: where the townspeople stand).
    let plates_shown = rig.dist > 300.0;
    for (p, mut tr, mut mat, mut vis) in &mut plates {
        vis.set_if_neq(if plates_shown { Visibility::Inherited } else { Visibility::Hidden });
        let (x, y, h) = base(p.0);
        let want = &colours.owner[match c.towns[p.0].owner {
            Some(Side::French) => 0,
            Some(Side::Allied) => 1,
            None => 2,
        }];
        if mat.0 != *want {
            mat.0 = want.clone();
        }
        // Towns outrank villages: a bigger diamond.
        let size = [26.0, 18.0, 13.0][c.towns[p.0].rank.min(2) as usize] * grow;
        tr.set_if_neq(Transform {
            translation: to3(&origin, x, y, h + 1.0 * grow),
            rotation: Quat::from_rotation_y(std::f32::consts::FRAC_PI_4),
            scale: Vec3::new(size, 1.0 * grow, size),
        });
    }
    // The siege: a bar under the banner, filling hour by hour (a sliver
    // while the besiegers have only just closed in).
    for (b, mut tr, mut mat, mut vis) in &mut bars {
        let Some(TownState::Siege { by, hours, of }) = s.sim.town_state(b.0 as u32) else {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        };
        vis.set_if_neq(Visibility::Inherited);
        let want = &colours.owner[by.idx()];
        if mat.0 != *want {
            mat.0 = want.clone();
        }
        let (x, y, h) = base(b.0);
        let full = 9.0 * grow;
        let done = (hours as f32 / of.max(1) as f32).clamp(0.08, 1.0);
        let fh = 2.4 * grow;
        tr.set_if_neq(Transform {
            translation: to3(&origin, x + full * done / 2.0, y, h + 16.0 * grow - 6.0 * grow - fh),
            scale: Vec3::new(full * done, fh, 0.5 * grow),
            ..default()
        });
    }
    for (m, mut tr, mut vis) in &mut marks {
        let t = &c.towns[m.0];
        let building = t.works.is_some_and(|(b, _, _)| b == m.1);
        let shown = t.has(m.1) || building;
        vis.set_if_neq(if shown { Visibility::Inherited } else { Visibility::Hidden });
        if !shown {
            continue;
        }
        let (x, y, h) = base(m.0);
        let size = 6.0 * grow;
        let tall = if building { size * 0.3 } else { size };
        let dx = (m.1 as usize as f32 - 1.0) * size * 1.4;
        tr.set_if_neq(Transform { translation: to3(&origin, x + dx, y - size * 3.0, h + tall / 2.0), scale: Vec3::new(size, tall, size), ..default() });
    }
}
