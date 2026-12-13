//! graphics: each regiment's command party, drawn where the drill book puts
//! it. Captains on the right of their companies, lieutenants and sergeants
//! as file-closers behind, the colour advanced at the centre with its guard,
//! the drums massed behind the centre, the chief of battalion mounted behind
//! them and the adjutant on a flank; sappers lead the French column. In
//! column the officers move to the flanks and the colour and drums into the
//! intervals between divisions; in square they all go inside. Cavalry
//! squadrons are led by their officers with a trumpeter on the right, and
//! a battery's captain rides behind his guns.
//!
//! None of this is in the sim: these figures are for the eye. They follow
//! their battalion's slots, walk (or ride) to their new places when it
//! changes formation, run with the men when it breaks, and vanish with the
//! battalion. They stand only in the figures zoom band.

use crate::{
    AppState, GameSet, Origin, meshes,
    sim_bridge::SimRes,
    to3,
    units::{FigureMaterial, Gait, Hidable, TAG_BEAT, TAG_EASE, TAG_FLAG, TAG_MOVING, TAG_QUAD, at_ease},
};
use bevy::{mesh::MeshTag, prelude::*};
use rl_sim::{Arm, Formation, Morale, Side, SlotParams, SoldierState};

pub struct CommandPlugin;

impl Plugin for CommandPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(AppState::Battle), setup)
            .add_systems(Update, (spawn_parties, place).chain().in_set(GameSet::Sync));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Role {
    Captain,
    Lieutenant,
    Sergeant,
    /// The colour guard, behind and beside the colour.
    Guard,
    Bearer,
    /// The colours themselves, carried 0.3 m ahead of the bearer.
    Colours,
    Drummer,
    Sapper,
    /// Chief of battalion (or squadron, or the battery captain), mounted.
    Chief,
    Adjutant,
    /// Cavalry: a squadron's leader, out in front.
    SquadronLeader,
    Trumpeter,
}

impl Role {
    pub fn mounted(self) -> bool {
        matches!(self, Role::Chief | Role::Adjutant | Role::SquadronLeader | Role::Trumpeter)
    }
}

/// One command figure's place in its battalion's frame: metres to the right
/// and forward of the battalion's position, and which way it faces in that
/// frame ((0, 1) is the battalion's front).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Post {
    pub role: Role,
    pub r: f32,
    pub f: f32,
    pub face: (f32, f32),
}

fn post(role: Role, r: f32, f: f32) -> Post {
    Post { role, r, f, face: (0.0, 1.0) }
}

fn n(x: rl_core::Fx) -> f32 {
    x.to_num()
}

/// Where the command party of a battalion of this arm, side, slot geometry
/// and formation stands. Pure, so the drill can be tested without a window.
pub fn layout(arm: Arm, side: Side, p: &SlotParams, form: Formation) -> Vec<Post> {
    let mut v = Vec::new();
    let (ranks, cos) = (p.ranks.max(1), p.companies.max(1));
    let (fw, rd, gap) = (n(p.file_w), n(p.rank_d), n(p.co_gap));
    let cw = p.per_company.div_ceil(ranks) as f32 * fw;
    let rear = -rd * (ranks - 1) as f32;
    match arm {
        Arm::Cavalry => {
            // Each squadron's leader two lengths ahead of its centre, the
            // trumpeter on its right; the colonel well out in front.
            let front = n(p.slot(form, 0).1);
            for c in 0..cos {
                let (a, b) = (c * p.per_company, c * p.per_company + p.per_company.saturating_sub(1));
                let ends = [p.slot(form, a), p.slot(form, b)];
                let (x0, x1) = (n(ends[0].0).min(n(ends[1].0)), n(ends[0].0).max(n(ends[1].0)));
                let fr = n(ends[0].1).max(n(ends[1].1));
                v.push(post(Role::SquadronLeader, (x0 + x1) / 2.0, fr + 4.0));
                v.push(post(Role::Trumpeter, x1 + 2.0, fr));
            }
            v.push(post(Role::Chief, 0.0, front + 11.0));
            return v;
        }
        Arm::Artillery => {
            let back = (0..cos * p.per_company).map(|s| n(p.slot(form, s).1)).fold(0.0f32, f32::min);
            v.push(post(Role::Chief, 0.0, back - 9.0));
            return v;
        }
        Arm::Infantry => {}
    }
    let drums = cos.min(8);
    let sappers = if side == Side::French { 4 } else { 0 };
    match form {
        Formation::Line => {
            let front = cw * cos as f32 + gap * (cos - 1) as f32;
            let x0 = -front / 2.0;
            for c in 0..cos {
                let left = x0 + (cw + gap) * c as f32;
                // Captain on the right of his company, in the front rank.
                v.push(post(Role::Captain, left + cw + 0.45, 0.0));
                // File-closers two paces behind the rear rank.
                v.push(post(Role::Lieutenant, left + cw * 0.5, rear - 2.2));
                v.push(post(Role::Sergeant, left + 0.6, rear - 1.6));
            }
            // The colour a half pace ahead at the centre, its guard behind.
            v.push(post(Role::Bearer, 0.0, 0.3));
            v.push(post(Role::Colours, 0.0, 0.6));
            v.push(post(Role::Guard, 0.0, -rd));
            v.push(post(Role::Guard, 0.0, -2.0 * rd));
            // Drums massed behind the centre, sappers beside them.
            for d in 0..drums {
                v.push(post(Role::Drummer, (d as f32 - (drums - 1) as f32 / 2.0) * 0.8, rear - 7.0));
            }
            for s in 0..sappers {
                v.push(post(Role::Sapper, (s as f32 - 1.5) * 0.8, rear - 8.6));
            }
            v.push(post(Role::Chief, 0.0, rear - 13.0));
            v.push(post(Role::Adjutant, front * 0.3, rear - 9.0));
        }
        Formation::Column => {
            // Two companies abreast to a division, 4 m between divisions
            // (the sim's slots); officers on the flanks.
            let divs = cos.div_ceil(2);
            let depth = rd * ranks as f32 + 4.0;
            let mid = depth * (cos as f32 / 2.0 - 1.0).max(0.0) / 2.0;
            let head = |d: u32| mid - depth * d as f32;
            let gap_mid = |d: u32| head(d) + rear - (rd + 4.0) / 2.0;
            for c in 0..cos {
                let (d, right) = (c / 2, c % 2 == 1);
                let flank = if right { cw + 0.7 } else { -cw - 0.7 };
                v.push(post(Role::Captain, flank, head(d)));
                v.push(post(Role::Sergeant, flank, head(d) + rear));
                v.push(post(Role::Lieutenant, if right { cw * 0.5 } else { -cw * 0.5 }, gap_mid(d)));
            }
            let kc = (divs / 2).saturating_sub(1);
            v.push(post(Role::Bearer, 0.0, gap_mid(kc) - 0.3));
            v.push(post(Role::Colours, 0.0, gap_mid(kc)));
            v.push(post(Role::Guard, -0.8, gap_mid(kc) - 0.5));
            v.push(post(Role::Guard, 0.8, gap_mid(kc) - 0.5));
            for d in 0..drums {
                let row = d / 4;
                let k = (d % 4) as f32 - 1.5;
                v.push(post(Role::Drummer, k * 0.8, gap_mid(kc + 1) + 0.6 - row as f32 * 1.0));
            }
            for s in 0..sappers {
                v.push(post(Role::Sapper, (s as f32 - 1.5) * 0.8, mid + 2.5));
            }
            v.push(post(Role::Chief, -cw - 4.0, mid - 2.0));
            v.push(post(Role::Adjutant, cw + 4.0, head(divs / 2)));
        }
        Formation::Square => {
            // Everyone inside: officers along the inner faces looking out,
            // the colour, drums and the mounted chief in the middle.
            let per_face = (cos * p.per_company).div_ceil(4);
            let side_m = per_face.div_ceil(ranks) as f32 * fw;
            let inner = side_m / 2.0 + rd - 1.4;
            let officers: Vec<Role> = (0..cos).flat_map(|_| [Role::Captain, Role::Lieutenant, Role::Sergeant]).collect();
            let total = officers.len().max(1) as f32;
            for (i, role) in officers.into_iter().enumerate() {
                let a = (i as f32 + 0.5) / total * std::f32::consts::TAU;
                let (c, s) = (a.cos(), a.sin());
                let k = inner.max(0.5) / c.abs().max(s.abs());
                v.push(Post { role, r: c * k, f: s * k, face: (c, s) });
            }
            let mid = (inner * 0.35).max(1.0);
            v.push(post(Role::Bearer, 0.0, mid - 0.3));
            v.push(post(Role::Colours, 0.0, mid));
            v.push(post(Role::Guard, -0.8, mid - 0.6));
            v.push(post(Role::Guard, 0.8, mid - 0.6));
            for d in 0..drums {
                v.push(post(Role::Drummer, (d as f32 - (drums - 1) as f32 / 2.0) * 0.8, -mid));
            }
            for s in 0..sappers {
                v.push(post(Role::Sapper, (s as f32 - 1.5) * 0.8, -mid - 1.2));
            }
            v.push(post(Role::Chief, 0.0, 0.0));
            v.push(post(Role::Adjutant, mid * 1.4, -mid * 0.5));
        }
    }
    v
}

/// One command figure.
#[derive(Component)]
struct Cmd {
    bn: u32,
    /// Index into the battalion's `layout`.
    k: u32,
    /// Where it stands now (world x, y) and which way it faces.
    at: Option<Vec2>,
    face: Vec2,
}

/// Battalions that already have a party.
#[derive(Resource, Default)]
struct Parties(usize);

#[derive(Resource)]
struct CmdKit {
    figure: Handle<FigureMaterial>,
    meshes: Vec<((Option<rl_sim::custom::Uniform>, usize, Role), Handle<Mesh>)>,
}

fn setup(mut commands: Commands, mut mats: ResMut<Assets<FigureMaterial>>) {
    let base = StandardMaterial { base_color: Color::WHITE, perceptual_roughness: 0.38, reflectance: 0.55, double_sided: true, cull_mode: None, ..default() };
    commands.insert_resource(CmdKit { figure: mats.add(FigureMaterial { base, extension: Gait { gait: Vec4::new(0.45, 0.05, 0.0, 0.0), ..default() } }), meshes: Vec::new() });
    commands.insert_resource(Parties::default());
}

fn paint(u: Option<rl_sim::custom::Uniform>, side: Side, arm: Arm) -> meshes::Uniform {
    match u {
        Some(u) => meshes::Uniform::from_sim(&u),
        None => match (arm, side) {
            (Arm::Cavalry, Side::French) => meshes::french_hussar(),
            (Arm::Cavalry, Side::Allied) => meshes::allied_dragoon(),
            (_, Side::French) => meshes::Uniform::french_line(),
            (_, Side::Allied) => meshes::Uniform::british_line(),
        },
    }
}

fn mesh_for(kit: &mut CmdKit, meshes: &mut Assets<Mesh>, u: Option<rl_sim::custom::Uniform>, side: Side, arm: Arm, role: Role) -> Handle<Mesh> {
    let key = (u, side.idx(), role);
    if let Some((_, h)) = kit.meshes.iter().find(|(k, _)| *k == key) {
        return h.clone();
    }
    let p = paint(u, side, arm);
    let allied = side == Side::Allied;
    let horse = [meshes::rgb(70, 46, 30), meshes::rgb(36, 28, 24)][side.idx()];
    let mesh = match role {
        Role::Captain | Role::Lieutenant => meshes::officer(&p, allied),
        Role::Sergeant | Role::Guard => meshes::soldier(&p),
        Role::Bearer => meshes::colour_bearer(&p),
        Role::Colours => meshes::colours(!allied),
        Role::Drummer => meshes::drummer(&p, allied),
        Role::Sapper => meshes::sapper(&p),
        Role::Chief | Role::Adjutant | Role::SquadronLeader => meshes::mounted_officer(&p, horse),
        Role::Trumpeter => meshes::trumpeter(&p),
    };
    let h = meshes.add(mesh);
    kit.meshes.push((key, h.clone()));
    h
}

fn spawn_parties(mut commands: Commands, mut kit: ResMut<CmdKit>, mut meshes: ResMut<Assets<Mesh>>, mut done: ResMut<Parties>, sim: Res<SimRes>, band: Option<Res<crate::bands::ZoomBand>>) {
    let s = &sim.sim;
    if done.0 == s.bns.len() {
        return;
    }
    let vis = if band.is_some_and(|b| b.0.is_some_and(|b| b != crate::bands::Band::Figures)) { Visibility::Hidden } else { Visibility::Inherited };
    for b in &s.bns[done.0..] {
        // The party's size is the same in every formation, so one spawn
        // serves for good; each figure keeps its index in the layout.
        let u = s.custom.dressed.then(|| s.custom.uniform(b.id)).flatten();
        for (k, p) in layout(b.kind, b.side, &b.slots, b.formation).iter().enumerate() {
            let mesh = mesh_for(&mut kit, &mut meshes, u, b.side, b.kind, p.role);
            commands.spawn((
                Cmd { bn: b.id, k: k as u32, at: None, face: Vec2::Y },
                Mesh3d(mesh),
                MeshMaterial3d(kit.figure.clone()),
                MeshTag::new(0),
                Transform::from_scale(Vec3::ZERO),
                Hidable,
                vis,
                DespawnOnExit(AppState::Battle),
            ));
        }
    }
    done.0 = s.bns.len();
}

fn local(facing: Vec2, r: f32, f: f32) -> Vec2 {
    Vec2::new(facing.y, -facing.x) * r + facing * f
}

fn hash(a: u32, b: u32) -> u32 {
    let mut x = a.wrapping_mul(0x9E37_79B9) ^ b.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^ (x >> 12)
}

/// Walk every command figure toward its post, at a walk or a trot, and set
/// its pose bits.
fn place(
    s: Res<SimRes>,
    time: Res<Time>,
    origin: Res<Origin>,
    band: Option<Res<crate::bands::ZoomBand>>,
    mut q: Query<(&mut Cmd, &mut Transform, &mut MeshTag)>,
    mut cache: Local<Vec<(u32, Formation, Vec<Post>)>>,
) {
    if band.is_some_and(|b| b.0.is_some_and(|b| b != crate::bands::Band::Figures)) {
        return;
    }
    let sim = &s.sim;
    let w = &sim.world;
    let dt = time.delta_secs().min(0.1);
    let t = time.elapsed_secs();
    for (mut c, mut tr, mut tag) in &mut q {
        let Some(b) = sim.bns.get(c.bn as usize) else { continue };
        if b.alive == 0 || b.aggregated || !s.shown(b.id) {
            tr.set_if_neq(Transform::from_scale(Vec3::ZERO));
            c.at = None;
            continue;
        }
        let bi = c.bn as usize;
        if cache.len() <= bi {
            cache.resize(bi + 1, (u32::MAX, Formation::Line, Vec::new()));
        }
        if cache[bi].0 != b.id || cache[bi].1 != b.formation {
            cache[bi] = (b.id, b.formation, layout(b.kind, b.side, &b.slots, b.formation));
        }
        let Some(p) = cache[bi].2.get(c.k as usize).copied() else {
            tr.set_if_neq(Transform::from_scale(Vec3::ZERO));
            continue;
        };
        let (fx, fy) = b.facing.to_f32();
        let facing = Vec2::new(fx, fy).normalize_or(Vec2::Y);
        let (bx, by) = b.pos.to_f32();
        let mut target = Vec2::new(bx, by) + local(facing, p.r, p.f);
        // Lieutenants pace slowly up and down behind their companies.
        if p.role == Role::Lieutenant && b.formation == Formation::Line && b.dest.is_none() {
            let ph = t * 0.12 + (hash(c.bn, c.k) & 0xff) as f32 * 0.1;
            target += local(facing, ph.sin() * 3.0, 0.0);
        }
        // A broken battalion's party runs with its men.
        if b.morale == Morale::Routing {
            let men = b.men.max(1);
            let start = hash(c.bn, c.k) % men;
            if let Some(k) = (0..men.min(60)).map(|i| (b.first + (start + i) % men) as usize).find(|&k| sim.soldiers.state[k] == SoldierState::Ok) {
                let (x, y) = sim.soldiers.pos[k].to_f32();
                target = Vec2::new(x, y) + local(facing, 0.8, -0.8);
            }
        }
        let at = c.at.unwrap_or(target);
        let gap = target - at;
        let d = gap.length();
        let pace = if p.role.mounted() { 7.0 } else { 3.2 };
        let step = (d * (1.0 - (-dt * 4.0).exp())).min(pace * dt);
        let next = if d > 30.0 { target } else { at + gap.normalize_or_zero() * step };
        let speed = if dt > 0.0 { (next - at).length() / dt } else { 0.0 };
        let moving = speed > 0.35 && !s.paused;
        // Face the way it walks when going somewhere, else its post's way.
        let want = if moving && d > 1.5 && b.dest.is_none() {
            gap.normalize_or(facing)
        } else {
            let (r, f) = p.face;
            local(facing, r, f).normalize_or(facing)
        };
        c.face = c.face.lerp(want, (dt * 5.0).min(1.0)).normalize_or(want);
        c.at = Some(next);
        let marching = b.dest.is_some() || b.charge.is_some();
        let fired = b.volley_tick != u64::MAX && sim.tick.saturating_sub(b.volley_tick) < 40;
        let beating = p.role == Role::Drummer && (marching || fired);
        let seed = hash(c.bn, c.k + 1000) & 0xffff;
        let bits = seed
            | if p.role == Role::Colours { TAG_FLAG } else { 0 }
            | if moving && p.role != Role::Colours { TAG_MOVING } else { 0 }
            | if p.role.mounted() { TAG_QUAD } else { 0 }
            | if !moving && at_ease(sim, b) { TAG_EASE } else { 0 }
            | if beating { TAG_BEAT } else { 0 };
        tag.set_if_neq(MeshTag::new(bits));
        let rot = Transform::IDENTITY.looking_to(Vec3::new(c.face.x, 0.0, -c.face.y), Vec3::Y).rotation;
        tr.set_if_neq(Transform { translation: to3(&origin, next.x, next.y, w.height_f32(next.x, next.y)), rotation: rot, scale: Vec3::ONE });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rl_rules::Rules;

    fn bn(ranks: u32) -> SlotParams {
        let mut r = Rules::baseline();
        r.ranks = ranks;
        SlotParams::new(&r, 6, 100)
    }

    /// No command figure stands on top of one of the men.
    #[test]
    fn the_party_stands_clear_of_the_ranks() {
        for ranks in [2, 3] {
            let p = bn(ranks);
            for form in [Formation::Line, Formation::Column, Formation::Square] {
                let men: Vec<(f32, f32)> = (0..600).map(|s| p.slot(form, s)).map(|(x, y)| (n(x), n(y))).collect();
                for q in layout(Arm::Infantry, Side::French, &p, form) {
                    let near = men.iter().map(|&(x, y)| ((x - q.r).powi(2) + (y - q.f).powi(2)).sqrt()).fold(f32::MAX, f32::min);
                    let clear = if q.role.mounted() { 1.5 } else { 0.3 };
                    assert!(near >= clear, "{ranks} ranks, {form:?}: {:?} at ({:.1}, {:.1}) is {near:.2} m from a man", q.role, q.r, q.f);
                }
            }
        }
    }

    /// The drill book's places: captains on the right of their companies in
    /// the front rank, file-closers and drums behind, the chief behind them.
    #[test]
    fn line_places_follow_the_drill() {
        let p = bn(3);
        let l = layout(Arm::Infantry, Side::French, &p, Formation::Line);
        let of = |r: Role| l.iter().filter(|q| q.role == r).copied().collect::<Vec<_>>();
        assert_eq!(of(Role::Captain).len(), 6);
        assert!(of(Role::Captain).iter().all(|q| q.f == 0.0));
        let rear = -n(p.rank_d) * 2.0;
        assert!(of(Role::Lieutenant).iter().all(|q| q.f < rear));
        let drums = of(Role::Drummer);
        let chief = of(Role::Chief)[0];
        assert!(drums.iter().all(|d| d.f < rear - 4.0 && d.r.abs() < 4.0));
        assert!(chief.f < drums[0].f && chief.r == 0.0);
        assert!(of(Role::Colours)[0].f > 0.0, "the colour is advanced");
        assert_eq!(of(Role::Sapper).len(), 4);
        assert!(layout(Arm::Infantry, Side::Allied, &p, Formation::Line).iter().all(|q| q.role != Role::Sapper));
    }

    /// In square the whole party is inside.
    #[test]
    fn in_square_the_party_is_inside() {
        let p = bn(3);
        let outer = (0..600).map(|s| p.slot(Formation::Square, s)).map(|(x, _)| n(x).abs()).fold(0.0f32, f32::max);
        for q in layout(Arm::Infantry, Side::French, &p, Formation::Square) {
            assert!(q.r.abs() < outer && q.f.abs() < outer, "{:?} outside", q.role);
        }
    }

    /// The party is the same size in every formation, so its figures can be
    /// spawned once and keep their index.
    #[test]
    fn party_size_is_the_same_in_every_formation() {
        for ranks in [2, 3] {
            let p = bn(ranks);
            let sizes: Vec<usize> = [Formation::Line, Formation::Column, Formation::Square].iter().map(|&f| layout(Arm::Infantry, Side::French, &p, f).len()).collect();
            assert!(sizes.iter().all(|&s| s == sizes[0]), "{sizes:?}");
        }
    }
}
