//! M14: the people of the towns, and their letters.
//!
//! Every patron of the campaign (a mayor, a commissary, an engineer, a
//! merchant, a priest, a smuggler, a retired colonel, a deserter) stands in
//! their town as a little figure in the miniature's style, dressed for what
//! they are. One who has something to ask waves now and then, and a sealed
//! letter floats over their head, growing with the camera distance so it
//! can be found from high up. The capital's letters come by a courier who
//! stands by the army's headquarters.
//!
//! Reading a letter (from the campaign map) flies the camera down to the
//! sender, who turns to face you, waves and talks, while a scroll unrolls
//! beside them with the letter, what it asks, its stakes, and Accept,
//! Decline or Close. Closing puts the camera back where it was.
//!
//! None of this is in the sim: the figures are for the eye, like the
//! command parties.

use crate::{
    AppState, GameSet, Launch, Origin,
    camera::CamRig,
    hud::{
        HudPointer,
        screens::Screen,
        theme::*,
        widgets::{PaperButton, button_with},
    },
    input::PLAYER,
    meshes::{MeshBuilder, rgb},
    sim_bridge::{Order, SimRes},
    to3,
};
use bevy::{picking::events::PointerClick, prelude::*};
use rl_sim::Command;
use rl_sim::politics::{PatronKind, Reply, TaskState};

pub struct TownsfolkPlugin;

impl Plugin for TownsfolkPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<LetterView>()
            .add_systems(OnEnter(AppState::Battle), setup)
            .add_systems(
                Update,
                (open_from_launch, place, animate, view_camera.before(crate::camera::camera_control), scroll)
                    .chain()
                    .in_set(GameSet::Present),
            )
            .add_observer(on_click);
    }
}

/// Figures stand only this close; beyond, only their letters show.
const FIGURES_M: f32 = 650.0;
/// The camera's distance and pitch when it comes down to a sender.
const VIEW_DIST: f32 = 7.5;
const VIEW_PITCH: f32 = 0.2;
/// Seconds the scroll takes to unroll.
const UNROLL_S: f32 = 0.7;
/// The patron index the government's courier uses.
pub const COURIER: u32 = u32::MAX;

/// The letter being read, and the camera as it was before.
#[derive(Resource, Default)]
pub struct LetterView {
    pub task: Option<u32>,
    /// Seconds since it opened.
    t: f32,
    before: Option<(Vec2, f32, f32, f32)>,
    /// The bearing the camera looks from, chosen for a clear view.
    look: Option<f32>,
    /// Ask the scroll to be written afresh.
    dirty: bool,
}

impl LetterView {
    pub fn open(&mut self, task: u32) {
        self.task = Some(task);
        self.t = 0.0;
        self.look = None;
        self.dirty = true;
    }
}

/// A townsperson: the patron they are, and where they stand (world metres).
#[derive(Component)]
struct Person {
    patron: u32,
    at: Vec2,
    facing: f32,
}
#[derive(Component)]
struct Arm;
#[derive(Component)]
struct Head;
/// The sealed letter over a sender's head.
#[derive(Component)]
struct Seal(u32);

#[derive(Component)]
struct ScrollRoot;
#[derive(Component)]
struct Sheet;

#[derive(Component, Clone, Copy)]
enum LetterAct {
    Accept,
    Decline,
    Close,
}

fn female(name: &str) -> bool {
    const SHE: [&str; 8] = ["Berthe", "Dora", "Fanny", "Hedwig", "Jeanne", "Louise", "Nanette", "Rosalie"];
    SHE.iter().any(|n| name.starts_with(n))
}

/// What a patron wears: (coat, waistcoat, legs, hat colour, hat kind).
/// Hats: 0 none, 1 tricorne, 2 top hat, 3 wide brim, 4 cap, 5 bicorne, 6 bonnet.
fn dress(kind: Option<PatronKind>, she: bool) -> ([f32; 4], [f32; 4], [f32; 4], [f32; 4], u8) {
    let black = rgb(28, 24, 22);
    match kind {
        None => (rgb(40, 84, 52), rgb(214, 176, 70), rgb(232, 228, 214), black, 5),
        Some(PatronKind::Mayor) if she => (rgb(120, 40, 52), rgb(236, 230, 214), rgb(70, 40, 50), rgb(236, 230, 214), 6),
        Some(PatronKind::Mayor) => (black, rgb(214, 176, 70), black, black, 1),
        Some(PatronKind::Quartermaster) => (rgb(92, 96, 104), rgb(200, 190, 160), rgb(200, 190, 160), black, 4),
        Some(PatronKind::Engineer) => (rgb(34, 40, 52), rgb(150, 30, 34), rgb(34, 40, 52), black, 5),
        Some(PatronKind::Merchant) if she => (rgb(52, 88, 96), rgb(236, 230, 214), rgb(40, 60, 70), rgb(236, 230, 214), 6),
        Some(PatronKind::Merchant) => (rgb(110, 72, 40), rgb(196, 170, 96), rgb(70, 52, 36), black, 2),
        Some(PatronKind::Priest) => (black, black, black, black, 3),
        Some(PatronKind::Smuggler) => (rgb(60, 62, 58), rgb(140, 40, 30), rgb(48, 44, 40), rgb(48, 44, 40), 4),
        Some(PatronKind::Colonel) => (rgb(120, 34, 34), rgb(214, 176, 70), rgb(232, 228, 214), black, 5),
        Some(PatronKind::Deserter) => (rgb(96, 90, 72), rgb(120, 110, 90), rgb(80, 74, 60), black, 0),
        Some(PatronKind::Government) => (rgb(40, 84, 52), rgb(214, 176, 70), rgb(232, 228, 214), black, 5),
    }
}

/// The body without its right arm or head: legs (or skirts), coat, the left arm.
fn body_mesh(coat: [f32; 4], vest: [f32; 4], legs: [f32; 4], she: bool, long: bool) -> Mesh {
    let mut m = MeshBuilder::default();
    let t = Transform::IDENTITY;
    let shoes = rgb(26, 22, 20);
    let stock = rgb(236, 232, 218);
    if she {
        // Skirts to the ground, a bodice and a shawl.
        for (y, w) in [(0.15, 0.26), (0.45, 0.23), (0.72, 0.19)] {
            m.cuboid(&t, Vec3::new(0.0, y, 0.0), Vec3::new(w, 0.16, w * 0.75), legs);
        }
        m.cuboid(&t, Vec3::new(0.0, 1.08, 0.0), Vec3::new(0.17, 0.26, 0.11), coat);
        m.cuboid(&t, Vec3::new(0.0, 1.24, 0.0), Vec3::new(0.2, 0.08, 0.13), vest);
    } else {
        m.cuboid(&t, Vec3::new(-0.09, 0.06, -0.03), Vec3::new(0.07, 0.06, 0.11), shoes);
        m.cuboid(&t, Vec3::new(0.09, 0.06, -0.03), Vec3::new(0.07, 0.06, 0.11), shoes);
        m.cuboid(&t, Vec3::new(-0.09, 0.27, 0.0), Vec3::new(0.065, 0.17, 0.075), stock);
        m.cuboid(&t, Vec3::new(0.09, 0.27, 0.0), Vec3::new(0.065, 0.17, 0.075), stock);
        m.cuboid(&t, Vec3::new(-0.09, 0.6, 0.0), Vec3::new(0.075, 0.17, 0.085), legs);
        m.cuboid(&t, Vec3::new(0.09, 0.6, 0.0), Vec3::new(0.075, 0.17, 0.085), legs);
        // Waistcoat under an open coat, tails behind (to the knee for a priest).
        m.cuboid(&t, Vec3::new(0.0, 1.02, -0.02), Vec3::new(0.17, 0.26, 0.11), vest);
        m.cuboid(&t, Vec3::new(-0.13, 1.06, 0.0), Vec3::new(0.08, 0.3, 0.125), coat);
        m.cuboid(&t, Vec3::new(0.13, 1.06, 0.0), Vec3::new(0.08, 0.3, 0.125), coat);
        m.cuboid(&t, Vec3::new(0.0, 1.06, 0.06), Vec3::new(0.2, 0.3, 0.07), coat);
        let tail = if long { 0.3 } else { 0.18 };
        m.cuboid(&t, Vec3::new(0.0, 0.76 - tail + 0.18, 0.08), Vec3::new(0.19, tail, 0.05), coat);
    }
    // Cravat, and the left arm at rest.
    m.cuboid(&t, Vec3::new(0.0, 1.33, -0.1), Vec3::new(0.07, 0.04, 0.02), stock);
    m.cuboid(&t, Vec3::new(-0.25, 1.05, 0.0), Vec3::new(0.055, 0.25, 0.06), coat);
    m.cuboid(&t, Vec3::new(-0.25, 0.77, 0.0), Vec3::new(0.045, 0.04, 0.045), rgb(222, 178, 150));
    m.build()
}

/// The right arm, hanging from the shoulder at the origin.
fn arm_mesh(coat: [f32; 4]) -> Mesh {
    let mut m = MeshBuilder::default();
    let t = Transform::IDENTITY;
    m.cuboid(&t, Vec3::new(0.0, -0.24, 0.0), Vec3::new(0.055, 0.25, 0.06), coat);
    m.cuboid(&t, Vec3::new(0.0, -0.52, 0.0), Vec3::new(0.045, 0.045, 0.045), rgb(222, 178, 150));
    m.build()
}

/// The head and hat, on the neck at the origin.
fn head_mesh(hat: [f32; 4], kind: u8, hair: [f32; 4]) -> Mesh {
    let mut m = MeshBuilder::default();
    let t = Transform::IDENTITY;
    let skin = rgb(222, 178, 150);
    let h = Vec3::new(0.0, 0.11, 0.0);
    m.cuboid(&t, h, Vec3::new(0.1, 0.11, 0.1), skin);
    m.cuboid(&t, h + Vec3::new(0.0, 0.02, 0.05), Vec3::new(0.105, 0.1, 0.06), hair);
    match kind {
        1 => {
            // Tricorne: a low crown and three cocked sides.
            m.cuboid(&t, h + Vec3::new(0.0, 0.14, 0.0), Vec3::new(0.11, 0.05, 0.11), hat);
            for a in [0.0f32, 2.1, 4.2] {
                let r = Transform::from_rotation(Quat::from_rotation_y(a));
                m.cuboid(&r, h + Vec3::new(0.0, 0.13, -0.15), Vec3::new(0.15, 0.04, 0.02), hat);
            }
        }
        2 => {
            m.cuboid(&t, h + Vec3::new(0.0, 0.11, 0.0), Vec3::new(0.17, 0.012, 0.17), hat);
            m.cuboid(&t, h + Vec3::new(0.0, 0.27, 0.0), Vec3::new(0.1, 0.15, 0.1), hat);
        }
        3 => {
            m.cuboid(&t, h + Vec3::new(0.0, 0.11, 0.0), Vec3::new(0.24, 0.012, 0.24), hat);
            m.cuboid(&t, h + Vec3::new(0.0, 0.17, 0.0), Vec3::new(0.1, 0.06, 0.1), hat);
        }
        4 => {
            m.cuboid(&t, h + Vec3::new(0.0, 0.13, 0.0), Vec3::new(0.11, 0.05, 0.11), hat);
            m.cuboid(&t, h + Vec3::new(0.0, 0.09, -0.12), Vec3::new(0.09, 0.01, 0.04), rgb(30, 26, 22));
        }
        5 => {
            m.cuboid(&t, h + Vec3::new(0.0, 0.15, 0.0), Vec3::new(0.2, 0.06, 0.06), hat);
            m.cuboid(&t, h + Vec3::new(0.0, 0.21, 0.0), Vec3::new(0.12, 0.04, 0.05), hat);
            m.cuboid(&t, h + Vec3::new(0.0, 0.2, -0.065), Vec3::new(0.035, 0.035, 0.01), rgb(236, 232, 218));
        }
        6 => {
            // A bonnet tied under the chin.
            m.cuboid(&t, h + Vec3::new(0.0, 0.08, 0.02), Vec3::new(0.13, 0.12, 0.12), hat);
            m.cuboid(&t, h + Vec3::new(0.0, 0.08, -0.11), Vec3::new(0.13, 0.13, 0.015), hat);
        }
        _ => {}
    }
    m.build()
}

/// The sealed letter: a sheet folded over, with a red wax seal.
fn seal_mesh() -> Mesh {
    let mut m = MeshBuilder::default();
    let t = Transform::IDENTITY;
    m.cuboid(&t, Vec3::ZERO, Vec3::new(0.32, 0.22, 0.02), rgb(240, 232, 208));
    m.cuboid(&t, Vec3::new(0.0, 0.0, -0.025), Vec3::new(0.08, 0.08, 0.012), rgb(170, 26, 24));
    m.cuboid(&t, Vec3::new(0.0, 0.0, 0.025), Vec3::new(0.08, 0.08, 0.012), rgb(170, 26, 24));
    m.build()
}

/// Is this spot open ground: no house, wall, tree or water within `margin` metres?
fn open(w: &rl_world::World, p: Vec2, margin: f32) -> bool {
    use rl_world::Ground;
    let g = w.ground_at_m(p.x as i64, p.y as i64);
    !g.is_water()
        && !matches!(g, Ground::Forest | Ground::Orchard | Ground::Swamp | Ground::Marsh)
        && w.building_near(((p.x * 10.0) as i64, (p.y * 10.0) as i64), (margin * 10.0) as i64).is_none()
}

/// Where a patron stands: in the street near the middle of their town,
/// clear of the houses, with room in front for the camera.
fn stand_at(w: &rl_world::World, town: Vec2, k: u32) -> Vec2 {
    let a0 = k as f32 * 2.399;
    let mut fallback = None;
    for r in [8.0f32, 12.0, 17.0, 23.0, 30.0, 40.0, 52.0] {
        for s in 0..12 {
            let a = a0 + s as f32 * std::f32::consts::TAU / 12.0;
            let p = town + Vec2::new(a.cos(), a.sin()) * r;
            if !open(w, p, 2.0) {
                continue;
            }
            fallback.get_or_insert(p);
            // Room for the camera on some side.
            let room = (0..8).any(|d| {
                let dir = Vec2::from_angle(d as f32 * std::f32::consts::FRAC_PI_4);
                (1..=8).all(|i| open(w, p + dir * i as f32, 0.8))
            });
            if room {
                return p;
            }
        }
    }
    fallback.unwrap_or(town + Vec2::new(a0.cos(), a0.sin()) * 9.0)
}

fn setup(mut commands: Commands, s: Res<SimRes>, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    let Some(c) = &s.sim.campaign else { return };
    let Some(p) = &c.politics else { return };
    let mat = materials.add(StandardMaterial { base_color: Color::WHITE, perceptual_roughness: 0.6, ..default() });
    let seal = meshes.add(seal_mesh());
    let hairs = [rgb(60, 40, 26), rgb(120, 90, 50), rgb(30, 26, 22), rgb(170, 160, 150)];
    let mut spawn = |commands: &mut Commands, patron: u32, kind: Option<PatronKind>, name: &str, at: Vec2, facing: f32| {
        let she = kind.is_some() && female(name);
        let (coat, vest, legs, hat, hk) = dress(kind, she);
        let hair = hairs[(name.len() + patron as usize) % hairs.len()];
        let long = kind == Some(PatronKind::Priest);
        let body = meshes.add(body_mesh(coat, vest, legs, she, long));
        let arm = meshes.add(arm_mesh(coat));
        let head = meshes.add(head_mesh(hat, hk, hair));
        commands
            .spawn((Person { patron, at, facing }, Transform::default(), Visibility::Hidden, Name::new(format!("townsperson: {name}"))))
            .with_children(|p| {
                p.spawn((Mesh3d(body), MeshMaterial3d(mat.clone()), Transform::default()));
                p.spawn((Arm, Mesh3d(arm), MeshMaterial3d(mat.clone()), Transform::from_xyz(0.25, 1.3, 0.0)));
                p.spawn((Head, Mesh3d(head), MeshMaterial3d(mat.clone()), Transform::from_xyz(0.0, 1.37, 0.0)));
            });
        commands.spawn((Seal(patron), Mesh3d(seal.clone()), MeshMaterial3d(mat.clone()), Transform::default(), Visibility::Hidden));
    };
    let w = &s.sim.world;
    for (k, pt) in p.patrons.iter().enumerate() {
        let (x, y) = c.towns[pt.town as usize].pos.to_f32();
        let at = stand_at(w, Vec2::new(x, y), k as u32);
        let facing = (at - Vec2::new(x, y)).to_angle();
        spawn(&mut commands, k as u32, Some(pt.kind), &pt.name, at, facing);
    }
    spawn(&mut commands, COURIER, None, "courier", Vec2::ZERO, 0.0);
}

/// The patron a task comes from (`COURIER` for the capital), if it is open.
fn sender(s: &SimRes, task: u32) -> Option<u32> {
    let p = s.sim.campaign.as_ref()?.politics.as_ref()?;
    let t = p.tasks.iter().find(|t| t.id == task)?;
    Some(t.patron.unwrap_or(COURIER))
}

/// Senders with an open letter for the player.
fn waiting(s: &SimRes) -> Vec<u32> {
    let Some(p) = s.sim.campaign.as_ref().and_then(|c| c.politics.as_ref()) else { return Vec::new() };
    p.open_tasks(PLAYER).filter(|t| t.reply.is_none()).map(|t| t.patron.unwrap_or(COURIER)).collect()
}

/// `--letter`: open the first letter waiting, for screenshots.
fn open_from_launch(launch: Res<Launch>, s: Res<SimRes>, mut view: ResMut<LetterView>, mut done: Local<bool>) {
    if *done || !launch.letter {
        return;
    }
    if let Some(t) = s.sim.campaign.as_ref().and_then(|c| c.politics.as_ref()).and_then(|p| p.open_tasks(PLAYER).find(|t| !launch.letter_patron || t.patron.is_some())) {
        view.open(t.id);
        *done = true;
    }
}

fn place(
    s: Res<SimRes>,
    origin: Res<Origin>,
    rig: Res<CamRig>,
    time: Res<Time>,
    view: Res<LetterView>,
    mut people: Query<(&mut Person, &mut Transform, &mut Visibility), Without<Seal>>,
    mut seals: Query<(&Seal, &mut Transform, &mut Visibility), Without<Person>>,
) {
    let w = &s.sim.world;
    let asking = waiting(&s);
    let viewing = view.task.and_then(|t| sender(&s, t));
    // The courier waits in our town nearest the army (the army itself may
    // stand in a flooded meadow), in the street.
    let hq = s.sim.campaign.as_ref().and_then(|c| {
        let from = s.sim.army_centre(PLAYER)?;
        let near = |mine: bool| {
            (0..c.towns.len()).filter(|&k| !mine || c.towns[k].owner == Some(PLAYER)).min_by_key(|&k| c.towns[k].pos.dist(from).to_num::<i64>())
        };
        let k = near(true).or(near(false))?;
        let (x, y) = c.towns[k].pos.to_f32();
        Some(stand_at(w, Vec2::new(x, y), 31))
    });
    let cam_xy = rig.focus - Vec2::new(rig.yaw.cos(), rig.yaw.sin()) * rig.dist * rig.pitch.cos();
    for (mut p, mut tr, mut vis) in &mut people {
        if p.patron == COURIER
            && let Some(at) = hq
            && (viewing != Some(COURIER) || p.at == Vec2::ZERO)
        {
            p.at = at;
        }
        let shown = rig.dist < FIGURES_M && (p.patron != COURIER || asking.contains(&COURIER) || viewing == Some(COURIER));
        vis.set_if_neq(if shown { Visibility::Inherited } else { Visibility::Hidden });
        if !shown {
            continue;
        }
        // The one being read turns to face you.
        let facing = if viewing == Some(p.patron) { (cam_xy - p.at).to_angle() } else { p.facing };
        let h = w.height_f32(p.at.x, p.at.y).max(0.0);
        let dir = Vec3::new(facing.cos(), 0.0, -facing.sin());
        let want = Transform::from_translation(to3(&origin, p.at.x, p.at.y, h)).looking_to(dir, Vec3::Y);
        tr.set_if_neq(want);
    }
    let grow = (rig.dist / 60.0).max(1.0);
    let t = time.elapsed_secs();
    for (seal, mut tr, mut vis) in &mut seals {
        let at = people.iter().find(|(p, _, _)| p.patron == seal.0).map(|(p, _, _)| p.at);
        let shown = asking.contains(&seal.0) && viewing != Some(seal.0) && at.is_some() && rig.dist < 6_000.0;
        vis.set_if_neq(if shown { Visibility::Inherited } else { Visibility::Hidden });
        let Some(at) = at else { continue };
        if !shown {
            continue;
        }
        let h = w.height_f32(at.x, at.y).max(0.0);
        let bob = (t * 2.0 + seal.0 as f32).sin() * 0.08 * grow;
        tr.set_if_neq(Transform {
            translation: to3(&origin, at.x, at.y, h + 2.3 + 0.6 * grow + bob),
            // Turned to the camera, rocking a little.
            rotation: Quat::from_rotation_y(rig.yaw - std::f32::consts::FRAC_PI_2) * Quat::from_rotation_z((t * 1.3).sin() * 0.15),
            scale: Vec3::splat(grow),
        });
    }
}

/// Senders with a letter wave now and then; the one being read waves and talks.
fn animate(
    s: Res<SimRes>,
    time: Res<Time>,
    view: Res<LetterView>,
    people: Query<(&Person, &Children, &Visibility)>,
    mut arms: Query<&mut Transform, (With<Arm>, Without<Head>)>,
    mut heads: Query<&mut Transform, (With<Head>, Without<Arm>)>,
) {
    let t = time.elapsed_secs();
    let asking = waiting(&s);
    let viewing = view.task.and_then(|t| sender(&s, t));
    for (p, kids, vis) in &people {
        if *vis == Visibility::Hidden {
            continue;
        }
        let ph = p.patron as f32 * 0.37;
        let (raise, swing, nod) = if viewing == Some(p.patron) {
            // A wave on arrival, then the arm talks.
            if view.t < 2.2 { (2.6, (t * 9.0).sin() * 0.35, 0.0) } else { (0.9 + (t * 2.3).sin() * 0.25, (t * 3.1).sin() * 0.2, (t * 8.0).sin() * 0.07) }
        } else if asking.contains(&p.patron) && (t * 0.45 + ph) % 3.0 < 1.0 {
            (2.6, (t * 9.0 + ph).sin() * 0.35, 0.0)
        } else {
            (0.0, 0.0, 0.0)
        };
        for &k in kids {
            if let Ok(mut tr) = arms.get_mut(k) {
                // Out to the side and up (about the local z axis), swinging.
                tr.rotation = Quat::from_rotation_z(raise + swing) * Quat::from_rotation_x(-0.15 * raise);
            }
            if let Ok(mut tr) = heads.get_mut(k) {
                tr.rotation = Quat::from_rotation_x(nod);
            }
        }
    }
}

/// While a letter is open, keep the camera close on its sender.
fn view_camera(
    time: Res<Time>,
    s: Res<SimRes>,
    mut view: ResMut<LetterView>,
    mut rig: ResMut<CamRig>,
    mut hp: ResMut<HudPointer>,
    mut screen: ResMut<Screen>,
    people: Query<&Person>,
) {
    let Some(task) = view.task else {
        if let Some((focus, dist, pitch, yaw)) = view.before.take() {
            rig.focus = focus;
            rig.dist = dist;
            rig.pitch = pitch;
            rig.yaw = yaw;
        }
        return;
    };
    let Some(who) = sender(&s, task) else {
        view.task = None;
        return;
    };
    if view.before.is_none() {
        view.before = Some((rig.focus, rig.dist, rig.pitch, rig.yaw));
        *screen = Screen::None;
    }
    view.t += time.delta_secs();
    hp.fly_to = None;
    let Some(p) = people.iter().find(|p| p.patron == who) else { return };
    // Look from in front of the sender, a little to their right, so they
    // stand left of centre and the scroll has the right of the screen; of
    // the bearings round them, take the one with the clearest ground
    // between them and the camera (no houses or trees in the way).
    let w = &s.sim.world;
    let yaw = *view.look.get_or_insert_with(|| {
        let front = Vec2::new(p.facing.cos(), p.facing.sin());
        let best = (0..16)
            .map(|k| (-front).to_angle() + 0.35 + k as f32 * std::f32::consts::TAU / 16.0)
            .min_by_key(|&yaw| {
                let back = -Vec2::new(yaw.cos(), yaw.sin());
                let blocked = (1..=10).filter(|&i| !open(w, p.at + back * (i as f32 * 0.85), 0.8)).count();
                blocked
            });
        let yaw = best.unwrap_or(0.0);
        debug!(
            "letter {task}: sender {who} at ({:.0}, {:.0}), ground {:?}, height {:.1} m; camera bearing {yaw:.2}",
            p.at.x,
            p.at.y,
            w.ground_at_m(p.at.x as i64, p.at.y as i64),
            w.height_f32(p.at.x, p.at.y)
        );
        yaw
    });
    let fwd = Vec2::new(yaw.cos(), yaw.sin());
    let right = Vec2::new(fwd.y, -fwd.x);
    let target = p.at + right * 1.6;
    let k = 1.0 - (-3.0 * time.delta_secs()).exp();
    let near = view.t > 0.05;
    rig.focus = if near { rig.focus.lerp(target, k) } else { rig.focus };
    rig.dist += (VIEW_DIST - rig.dist) * k;
    rig.pitch += (VIEW_PITCH - rig.pitch) * k;
    let dyaw = (yaw - rig.yaw + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
    rig.yaw += dyaw * k;
}

/// The scroll: two rollers and a sheet that unrolls between them.
fn scroll(
    mut commands: Commands,
    s: Res<SimRes>,
    fonts: Option<Res<HudFonts>>,
    mut view: ResMut<LetterView>,
    roots: Query<Entity, With<ScrollRoot>>,
    mut sheets: Query<&mut Node, With<Sheet>>,
) {
    let open = view.task.is_some();
    if !open || view.dirty {
        for e in &roots {
            commands.entity(e).despawn();
        }
    }
    let Some(task) = view.task else { return };
    if view.dirty {
        view.dirty = false;
        let (Some(f), Some(c)) = (fonts, s.sim.campaign.as_ref()) else { return };
        let Some(p) = &c.politics else { return };
        let Some(t) = p.tasks.iter().find(|t| t.id == task) else { return };
        let from = match t.patron {
            None => format!("From the capital, by courier ({})", p.gov(PLAYER).kind.name()),
            Some(k) => {
                let pt = &p.patrons[k as usize];
                let title = pt.kind.title();
                let who = if title.is_empty() { pt.name.clone() } else { format!("{title} {}", pt.name) };
                format!("From {who}, of {}", c.towns[pt.town as usize].name)
            }
        };
        let days = t.deadline.saturating_sub(s.sim.tick) / rl_sim::politics::DAY;
        let state = match (t.state, t.reply) {
            (TaskState::Open, None) => format!("Awaiting your answer. {days} days remain."),
            (TaskState::Open, Some(_)) => format!("You have promised it. {days} days remain."),
            (TaskState::Met, _) => "Done.".into(),
            (TaskState::Failed, _) => "Not done in time.".into(),
            (TaskState::Declined, _) => "Declined.".into(),
        };
        let wood = Color::srgb(0.42, 0.27, 0.14);
        let roller = || {
            (
                Node { width: percent(106), height: px(16), border_radius: BorderRadius::all(px(8)), ..default() },
                BackgroundColor(wood),
                BoxShadow::new(Color::srgba(0.0, 0.0, 0.0, 0.45), px(0), px(2), px(0), px(5)),
            )
        };
        let answerable = t.state == TaskState::Open && t.reply.is_none();
        commands
            .spawn((
                Node {
                    position_type: PositionType::Absolute,
                    right: percent(7),
                    top: percent(15),
                    width: px(440),
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::Center,
                    ..default()
                },
                GlobalZIndex(60),
                ScrollRoot,
                Name::new("hud: letter"),
            ))
            .with_children(|r| {
                r.spawn(roller());
                r.spawn((
                    Node {
                        width: percent(100),
                        max_height: px(0),
                        overflow: Overflow::clip(),
                        flex_direction: FlexDirection::Column,
                        padding: UiRect::axes(px(22), px(0)),
                        row_gap: px(8),
                        ..default()
                    },
                    BackgroundColor(PAPER_HI),
                    Sheet,
                ))
                .with_children(|p| {
                    p.spawn(Node { height: px(10), ..default() });
                    p.spawn(label(&f.body, &from, 14.0, INK_SOFT));
                    p.spawn(rule());
                    p.spawn(label(&f.body, &t.text, 17.0, INK));
                    p.spawn(rule());
                    p.spawn(label(&f.body, format!("If done: {}", t.reward.describe()), 14.0, GOOD));
                    if t.patron.is_none() {
                        p.spawn(label(&f.body, format!("If not: {}", t.penalty.describe()), 14.0, BAD));
                    } else {
                        p.spawn(label(&f.body, "Declining a favour costs you nothing at home.", 14.0, INK_SOFT));
                    }
                    p.spawn(label(&f.body, &state, 13.0, INK_SOFT));
                    p.spawn(Node { flex_direction: FlexDirection::Row, column_gap: px(10), justify_content: JustifyContent::Center, margin: UiRect::vertical(px(6)), ..default() })
                        .with_children(|b| {
                            if answerable {
                                button_with(b, &f.body, "Accept", 15.0, PaperButton::default(), Node::default(), LetterAct::Accept);
                                button_with(b, &f.body, "Decline", 15.0, PaperButton::default(), Node::default(), LetterAct::Decline);
                            }
                            button_with(b, &f.body, "Close", 15.0, PaperButton::default(), Node::default(), LetterAct::Close);
                        });
                    p.spawn(Node { height: px(10), ..default() });
                });
                r.spawn(roller());
            });
        return;
    }
    // Unroll: ease the sheet open after the camera has come down a little.
    let u = ((view.t - 0.35) / UNROLL_S).clamp(0.0, 1.0);
    let ease = 1.0 - (1.0 - u).powi(3);
    for mut n in &mut sheets {
        n.max_height = px(ease * 640.0);
    }
}

fn on_click(mut click: On<PointerClick>, acts: Query<&LetterAct>, mut view: ResMut<LetterView>, mut orders: MessageWriter<Order>) {
    let Ok(&act) = acts.get(click.entity) else { return };
    click.propagate(false);
    let Some(task) = view.task else { return };
    match act {
        LetterAct::Accept => {
            orders.write(Order::Sim(Command::Answer { side: PLAYER, task, reply: Reply::Accept }));
        }
        LetterAct::Decline => {
            orders.write(Order::Sim(Command::Answer { side: PLAYER, task, reply: Reply::Decline }));
        }
        LetterAct::Close => {}
    }
    view.task = None;
}
