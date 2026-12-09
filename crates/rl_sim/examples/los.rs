use rl_core::fxi;
use rl_world::{World, WorldParams};
fn main() {
    let w = World::generate(WorldParams { seed: 1809, size_m: 6_144, spacing_m: 16 });
    let (site, dir) = rl_sim::scenario::open_ground(&w, 600);
    println!("battle {:?} open {:?} dir {:?}", w.battle_site().0.to_f32(), site.to_f32(), dir.to_f32());
    for d in (0..=600).step_by(50) {
        let p = site + dir.scale(fxi(d));
        println!("{d:>4} m  h={:.1}  {:?}", w.height_at(p).to_num::<f32>(), w.ground_at(p));
    }
    let mut c = std::collections::BTreeMap::new();
    for y in (0..6144).step_by(64) { for x in (0..6144).step_by(64) { *c.entry(format!("{:?}", w.ground_at(rl_core::V2::from_int(x,y)))).or_insert(0) += 1; } }
    println!("{c:?}");
}
